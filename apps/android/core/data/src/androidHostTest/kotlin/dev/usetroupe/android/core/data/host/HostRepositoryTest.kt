package dev.usetroupe.android.core.data.host

import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.crypto.KeystoreDeviceSigner
import dev.usetroupe.android.core.data.db.ChatCacheEntity
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.inMemory
import dev.usetroupe.android.core.data.testing.SoftwareKeyPairs
import dev.usetroupe.android.core.data.testing.SoftwareSecretKeys
import dev.usetroupe.android.core.net.connect.ConnectRoute
import dev.usetroupe.android.core.net.connect.ConnectRouteKind
import dev.usetroupe.android.core.net.connect.FleetHost
import java.io.IOException
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** Fleet upserts, the key pin, sealed credentials and the ordered host removal. */
@RunWith(RobolectricTestRunner::class)
class HostRepositoryTest {
    private lateinit var db: TroupeDb
    private lateinit var hostKeys: RecordingHostKeys
    private lateinit var repository: HostRepository

    private var now = 1_700_000_000_000L

    @Before
    fun setUp() {
        db = TroupeDb.inMemory(RuntimeEnvironment.getApplication())
        hostKeys = RecordingHostKeys()
        repository =
            HostRepository(
                db = db,
                secrets = AesGcmSecretCipher(SoftwareSecretKeys()),
                hostKeys = hostKeys,
                clock = { now },
            )
    }

    @After
    fun tearDown() {
        db.close()
    }

    private fun fleetHost(
        hostId: String = "host-a",
        displayName: String = "Studio Mac",
        publicSpki: String = SPKI_A,
        e2eeOnly: Boolean = false,
        lastSeenAtMs: Long = 1_700_000_100_000,
        routes: List<ConnectRoute> = ROUTES,
    ) = FleetHost(
        hostId = hostId,
        displayName = displayName,
        publicSpki = publicSpki,
        e2eeOnly = e2eeOnly,
        online = true,
        relayConnected = true,
        lastSeenAtMs = lastSeenAtMs,
        managedHostname = "studio.usetroupe.dev",
        routes = routes,
    )

    @Test
    fun mergeFleetKeepsOneRowPerHostAndTheOriginalAddedAt() = runBlocking {
        repository.mergeFleet(listOf(fleetHost(displayName = "Studio Mac")))
        val addedAt = repository.findHost("host-a")?.addedAt
        now += 60_000

        repository.mergeFleet(
            listOf(fleetHost(displayName = "Studio Mac (office)"), fleetHost(hostId = "host-a"))
        )

        val hosts = repository.observeHosts().first()
        assertEquals(1, hosts.size)
        val host = checkNotNull(hosts.single())
        assertEquals("Studio Mac (office)", host.name)
        assertEquals(addedAt, host.addedAt)
        assertEquals(1_700_000_100_000, host.lastSeenAt)
    }

    @Test
    fun aHostWasLastSeenWhenItsLinkWentAway() = runBlocking {
        repository.mergeFleet(listOf(fleetHost(), fleetHost(hostId = "host-b")))
        val connected = MutableStateFlow(emptySet<String>())
        val follow = launch { repository.followLastSeen(connected, everyMs = 50) }
        suspend fun seenAt(at: Long) = withTimeout(10_000) { repository.observeHost("host-a").first { it?.lastSeenAt == at } }

        now = 1_700_000_200_000
        connected.value = setOf("host-a")
        seenAt(1_700_000_200_000)

        now = 1_700_000_260_000
        seenAt(1_700_000_260_000)

        now = 1_700_000_290_000
        connected.value = emptySet()
        seenAt(1_700_000_290_000)

        now = 1_700_000_900_000
        delay(200)
        assertEquals("gone, so not seen any more", 1_700_000_290_000, repository.findHost("host-a")?.lastSeenAt)
        assertEquals("never connected", 1_700_000_100_000, repository.findHost("host-b")?.lastSeenAt)
        follow.cancel()
    }

    @Test
    fun routesKeepTheServerOrderWithTheRelayLast() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))

        val host = checkNotNull(repository.findHost("host-a"))

        assertEquals(
            listOf(
                "http://192.168.1.20:8787",
                "https://studio.usetroupe.dev",
                "https://connect.usetroupe.dev",
            ),
            host.routes.map { it.url },
        )
        assertEquals(ConnectRouteKind.LAN, host.routes[0].kind)
        assertEquals(ConnectRouteKind.RELAY, host.routes.last().kind)
        assertEquals(now, host.routes[0].firstSeenAt)
    }

    @Test
    fun aSecondFleetReplyKeepsTheFirstSeenTimeOfAKnownRoute() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))
        val firstSeen = checkNotNull(repository.findHost("host-a")).routes[0].firstSeenAt
        now += 30_000

        repository.mergeFleet(listOf(fleetHost()))

        val route = checkNotNull(repository.findHost("host-a")).routes[0]
        assertEquals(firstSeen, route.firstSeenAt)
        assertEquals(now, route.lastSeenAt)
    }

    @Test
    fun aDifferentAdvertisedKeyNeverReplacesThePin() = runBlocking {
        repository.mergeFleet(listOf(fleetHost(publicSpki = SPKI_A)))

        val mismatches = repository.mergeFleet(listOf(fleetHost(publicSpki = SPKI_B)))

        assertEquals(1, mismatches.size)
        assertEquals("host-a", mismatches.single().hostId)
        assertEquals(SPKI_A, mismatches.single().pinnedPublicSpki)
        assertEquals(SPKI_B, mismatches.single().advertisedPublicSpki)
        assertEquals(SPKI_A, checkNotNull(repository.findHost("host-a")).pinnedPublicSpki)
        assertEquals(1, db.hostDao().count())
    }

    @Test
    fun theFingerprintIsThePairingFingerprintOfThePinnedKey() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))

        val host = checkNotNull(repository.findHost("host-a"))

        assertEquals(
            dev.usetroupe.android.core.net.crypto.HostFingerprint.of(SPKI_A),
            host.fingerprint,
        )
        assertTrue(host.fingerprint.isNotEmpty())
    }

    @Test
    fun aCredentialIsSealedInTheRowAndOpensThroughTheRepository() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))

        repository.saveCredential("host-a", CREDENTIAL, deviceId = "device-7", access = AccessLevel.FULL_CONTROL)

        val stored = checkNotNull(repository.loadCredential("host-a"))
        assertEquals(CREDENTIAL, stored.credential)
        assertEquals("device-7", stored.deviceId)
        assertEquals(AccessLevel.FULL_CONTROL, stored.access)
        assertFalse("the credential never appears in toString", stored.toString().contains(CREDENTIAL))

        val row = checkNotNull(db.hostCredentialDao().find("host-a"))
        assertFalse(
            "the row holds ciphertext, not the credential",
            row.credential.contentEquals(CREDENTIAL.encodeToByteArray()),
        )
        assertFalse(row.toString().contains(CREDENTIAL))
    }

    @Test
    fun aCredentialWithoutItsHostRowIsRefused() = runBlocking {
        val failure =
            runCatching {
                repository.saveCredential("host-missing", CREDENTIAL, null, AccessLevel.VIEW_ONLY)
            }.exceptionOrNull()

        assertNotNull("the foreign key refuses an orphan credential", failure)
        assertNull(repository.loadCredential("host-missing"))
    }

    @Test
    fun anUnreadableCredentialRowReadsAsUnenrolledAndIsDropped() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))
        repository.saveCredential("host-a", CREDENTIAL, null, AccessLevel.VIEW_ONLY)
        // Simulate a Keystore key that rotated away: the blob no longer opens.
        db.hostCredentialDao().upsert(
            checkNotNull(db.hostCredentialDao().find("host-a")).copy(credential = byteArrayOf(1, 2, 3))
        )

        assertNull(repository.loadCredential("host-a"))
        assertNull(db.hostCredentialDao().find("host-a"))
    }

    @Test
    fun removingAHostClearsChatsThenCredentialThenKeyThenRow() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))
        repository.saveCredential("host-a", CREDENTIAL, null, AccessLevel.VIEW_ONLY)
        db.chatCacheDao().upsert(
            ChatCacheEntity("host-a", "session-1", null, "Chat", null, now, 0, null, 0, "idle")
        )
        hostKeys.signer("host-a").publicSpki
        assertTrue(hostKeys.contains("host-a"))

        repository.removeHost("host-a")

        assertEquals(0, db.hostDao().count())
        assertNull(db.hostCredentialDao().find("host-a"))
        assertEquals(0, db.chatCacheDao().countForHost("host-a"))
        assertEquals(listOf("host-a"), hostKeys.deleted)
        assertFalse(hostKeys.contains("host-a"))
    }

    @Test
    fun aFailedKeyDeleteLeavesTheRowSoRemovalCanBeRetried() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))
        repository.saveCredential("host-a", CREDENTIAL, null, AccessLevel.VIEW_ONLY)
        hostKeys.failOnDelete = true

        val failure = runCatching { repository.removeHost("host-a") }.exceptionOrNull()

        val removal = failure as? HostRemovalException
        assertNotNull("the step is reported", removal)
        assertEquals(RemovalStep.KEY, removal?.step)
        assertEquals("host-a", removal?.hostId)
        assertEquals("the row survives for the retry", 1, db.hostDao().count())
        assertNull("the credential is already gone", db.hostCredentialDao().find("host-a"))

        hostKeys.failOnDelete = false
        repository.removeHost("host-a")
        assertEquals(0, db.hostDao().count())
    }

    @Test
    fun theLastGoodRouteIsRememberedPerNetwork() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))

        repository.recordLastGoodRoute("host-a", "network-wifi", "http://192.168.1.20:8787")
        repository.recordLastGoodRoute("host-a", "network-cellular", "https://studio.usetroupe.dev")

        assertEquals(
            "http://192.168.1.20:8787",
            repository.lastGoodRoute("host-a", "network-wifi"),
        )
        assertEquals(
            "https://studio.usetroupe.dev",
            repository.lastGoodRoute("host-a", "network-cellular"),
        )
        assertNull(repository.lastGoodRoute("host-a", "network-unknown"))
        assertEquals(
            mapOf(
                "network-wifi" to "http://192.168.1.20:8787",
                "network-cellular" to "https://studio.usetroupe.dev",
            ),
            checkNotNull(repository.findHost("host-a")).lastRouteByNetwork,
        )
    }

    @Test
    fun networkHintsAreCapped() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))

        repeat(HostRepository.NETWORK_HINT_LIMIT + 4) { index ->
            repository.recordLastGoodRoute("host-a", "network-$index", "https://route-$index.example")
        }

        val hints = checkNotNull(repository.findHost("host-a")).lastRouteByNetwork
        assertEquals(HostRepository.NETWORK_HINT_LIMIT, hints.size)
        assertEquals("https://route-19.example", hints["network-19"])
        assertNull("the oldest hint was dropped", hints["network-0"])
    }

    @Test
    fun aNetworkStillInUseSurvivesTheHintCap() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))
        repeat(HostRepository.NETWORK_HINT_LIMIT) { index ->
            repository.recordLastGoodRoute("host-a", "network-$index", "https://route-$index.example")
        }

        // The oldest hint is used again, then a new network arrives.
        repository.recordLastGoodRoute("host-a", "network-0", "https://route-0.example")
        repository.recordLastGoodRoute("host-a", "network-new", "https://route-new.example")

        val hints = checkNotNull(repository.findHost("host-a")).lastRouteByNetwork
        assertEquals(HostRepository.NETWORK_HINT_LIMIT, hints.size)
        assertEquals(
            "the hint used again is not the one evicted",
            "https://route-0.example",
            hints["network-0"],
        )
        assertNull("the least recently used hint goes instead", hints["network-1"])
        assertEquals("https://route-new.example", hints["network-new"])
    }

    @Test
    fun saveHostPinsTheKeyAndLaterCallsDoNotMoveIt() = runBlocking {
        repository.saveHost("host-paired", "Paired Mac", SPKI_A, e2eeOnly = true)

        val updated = repository.saveHost("host-paired", "Paired Mac", SPKI_B, e2eeOnly = true)

        assertEquals(SPKI_A, updated.pinnedPublicSpki)
        assertTrue(updated.e2eeOnly)
        assertEquals(1, db.hostDao().count())
    }

    @Test
    fun archivingHidesAHostFromTheActiveList() = runBlocking {
        repository.mergeFleet(listOf(fleetHost()))

        repository.setArchived("host-a", true)

        assertEquals(0, repository.observeActiveHosts().first().size)
        assertEquals(1, repository.observeHosts().first().size)
        assertTrue(checkNotNull(repository.findHost("host-a")).archived)
    }

    /** Records deletions and can be made to fail, to prove the removal order. */
    private class RecordingHostKeys : HostKeyManager {
        private val keys = SoftwareKeyPairs()
        val deleted = mutableListOf<String>()
        var failOnDelete = false

        override fun signer(hostId: String) = KeystoreDeviceSigner(hostId, keys)

        override fun delete(hostId: String) {
            if (failOnDelete) throw IOException("keystore unavailable")
            deleted += hostId
            keys.delete(dev.usetroupe.android.core.data.crypto.deviceKeyAlias(hostId))
        }

        override fun contains(hostId: String): Boolean =
            keys.contains(dev.usetroupe.android.core.data.crypto.deviceKeyAlias(hostId))
    }

    private companion object {
        const val CREDENTIAL = "cred_abcdefghijklmnop"

        /** 91-byte P-256 SPKIs, as the Worker emits them. */
        const val SPKI_A =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEUaffY4mi7plhi0IVL6NAy8W-8mN-8XsgOgpvEjBoaARaAgOBDprCFEevSsvXMvw5HqNBRG63HW4dxQpC5kDC7g"
        const val SPKI_B =
            "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEUaffY4mi7plhi0IVL6NAy8W-8mN-8XsgOgpvEjBoaARaAgOBDprCFEevSsvXMvw5HqNBRG63HW4dxQpC5kDC7w"

        val ROUTES =
            listOf(
                ConnectRoute("http://192.168.1.20:8787", ConnectRouteKind.LAN),
                ConnectRoute("https://studio.usetroupe.dev", ConnectRouteKind.TUNNEL),
                ConnectRoute("https://connect.usetroupe.dev", ConnectRouteKind.RELAY),
            )
    }
}
