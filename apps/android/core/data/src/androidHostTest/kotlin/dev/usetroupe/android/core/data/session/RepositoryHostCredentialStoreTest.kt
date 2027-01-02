package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.crypto.KeystoreDeviceSigner
import dev.usetroupe.android.core.data.crypto.deviceKeyAlias
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.inMemory
import dev.usetroupe.android.core.data.host.AccessLevel
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.testing.SoftwareKeyPairs
import dev.usetroupe.android.core.data.testing.SoftwareSecretKeys
import dev.usetroupe.android.core.model.DeviceAccess
import dev.usetroupe.android.core.model.DeviceId
import dev.usetroupe.android.core.net.ws.HostCredential
import dev.usetroupe.android.core.net.ws.RefusalReason
import kotlinx.coroutines.runBlocking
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

/** The socket's trust store over the saved hosts: sealed credential, access, and clearing trust. */
@RunWith(RobolectricTestRunner::class)
class RepositoryHostCredentialStoreTest {
    private lateinit var db: TroupeDb
    private lateinit var hosts: HostRepository
    private lateinit var keys: Keys
    private lateinit var store: RepositoryHostCredentialStore

    private class Keys : HostKeyManager {
        val pairs = SoftwareKeyPairs()
        val deleted = mutableListOf<String>()

        override fun signer(hostId: String) = KeystoreDeviceSigner(hostId, pairs)

        override fun delete(hostId: String) {
            deleted += hostId
            pairs.delete(deviceKeyAlias(hostId))
        }

        override fun contains(hostId: String): Boolean = pairs.contains(deviceKeyAlias(hostId))
    }

    @Before
    fun setUp() {
        db = TroupeDb.inMemory(RuntimeEnvironment.getApplication())
        keys = Keys()
        hosts = HostRepository(db, AesGcmSecretCipher(SoftwareSecretKeys()), keys)
        store = RepositoryHostCredentialStore(hosts, db, keys, installId = DeviceId("install-1"))
        runBlocking { hosts.saveHost("host-a", "Studio", pinnedPublicSpki = "spki-a") }
    }

    @After
    fun tearDown() {
        db.close()
    }

    @Test
    fun aHostWithoutACredentialIsNotEnrolled() = runBlocking {
        assertNull(store.credential("host-a"))
        assertFalse(store.isEnrolled("host-a"))
    }

    @Test
    fun anIssuedCredentialRoundTripsSealedAndStartsViewOnly() = runBlocking {
        store.saveCredential("host-a", HostCredential(DeviceId("device-7"), "cred-secret"))

        assertEquals(HostCredential(DeviceId("device-7"), "cred-secret"), store.credential("host-a"))
        assertEquals(AccessLevel.VIEW_ONLY, hosts.loadCredential("host-a")?.access)
        val row = checkNotNull(db.hostCredentialDao().find("host-a"))
        assertFalse(row.credential.decodeToString().contains("cred-secret"))
    }

    @Test
    fun theGrantedAccessIsStoredAndKeptAcrossANewCredential() = runBlocking {
        store.saveCredential("host-a", HostCredential(DeviceId("device-7"), "cred-1"))
        store.recordAccess("host-a", DeviceAccess.FullControl)
        store.saveCredential("host-a", HostCredential(DeviceId("device-7"), "cred-2"))

        val stored = checkNotNull(hosts.loadCredential("host-a"))
        assertEquals(AccessLevel.FULL_CONTROL, stored.access)
        assertEquals("cred-2", stored.credential)
    }

    @Test
    fun aCredentialWithoutARegistryIdIsSentUnderTheInstallId() = runBlocking {
        hosts.saveCredential("host-a", "cred-1", deviceId = null, access = AccessLevel.VIEW_ONLY)

        assertEquals(DeviceId("install-1"), store.credential("host-a")?.deviceId)
    }

    @Test
    fun clearingTrustDropsCredentialKeyJournalAndCursorsButKeepsTheHost() = runBlocking {
        store.saveCredential("host-a", HostCredential(DeviceId("device-7"), "cred-1"))
        keys.signer("host-a").publicSpki
        val sessions = RoomSessionStore(db)
        sessions.addCommand(JournaledCommand("host-a", "turn-1", "send_prompt", "{}", "sess-1", 1))
        sessions.saveCursor(StoredCursor("host-a", "sess-1", "e1", 4))
        assertTrue(keys.contains("host-a"))

        store.clearTrust("host-a", RefusalReason.Revoked("AUTH_REVOKED"))

        assertNull(store.credential("host-a"))
        assertEquals(listOf("host-a"), keys.deleted)
        assertFalse(keys.contains("host-a"))
        assertTrue(sessions.journal("host-a").isEmpty())
        assertNull(sessions.cursor("host-a", "sess-1"))
        assertNotNull("the host and its offline chats stay for Pair again", hosts.findHost("host-a"))
    }
}
