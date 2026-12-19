package dev.usetroupe.android.core.data.session

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.SecretCipher
import dev.usetroupe.android.core.data.testing.OtherSoftwareSecretKeys
import dev.usetroupe.android.core.data.testing.SoftwareSecretKeys
import dev.usetroupe.android.core.net.connect.ConnectEntitlement
import dev.usetroupe.android.core.net.connect.ConnectUser
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The Connect session store: a round trip through a software key, the token sealed on disk,
 * the account summary readable, and the expiry the Worker enforces.
 */
class ConnectSessionStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var file: File
    private val scopes = mutableListOf<CoroutineScope>()

    @Before
    fun setUp() {
        file = File(folder.newFolder("datastore"), "connect_session.preferences_pb")
    }

    @After
    fun tearDown() {
        closeStores()
    }

    /** A store over [file] with its own DataStore scope, so each one can be closed cleanly. */
    private fun store(cipher: SecretCipher = AesGcmSecretCipher(SoftwareSecretKeys())): ConnectSessionStore {
        val scope = CoroutineScope(Dispatchers.IO + SupervisorJob())
        scopes += scope
        val dataStore = PreferenceDataStoreFactory.create(scope = scope, produceFile = { file })
        return ConnectSessionStore(dataStore, cipher, clock = { NOW_MS })
    }

    /**
     * Closes every store opened over [file]. DataStore refuses two live instances on one file,
     * so the reopen tests must wait for the first instance's scope to finish deregistering the
     * path rather than just cancelling it.
     */
    private fun closeStores() {
        val open = scopes.toList()
        scopes.clear()
        runBlocking { open.forEach { it.coroutineContext.job.cancelAndJoin() } }
    }

    @Test
    fun aSavedSessionRoundTripsThroughEncryption() = runBlocking {
        val store = store()

        store.save(SESSION)
        val loaded = checkNotNull(store.load())

        assertEquals(SESSION, loaded)
        assertEquals("tcs_0123456789abcdef", loaded.sessionToken)
        assertEquals("octocat", loaded.user.githubLogin)
        assertEquals("pro", loaded.entitlement.plan)
        assertTrue(store.hasSession())
    }

    @Test
    fun theSessionSurvivesAFreshStoreOverTheSameFile() = runBlocking {
        store().save(SESSION)
        closeStores()

        val reopened = store().load()

        assertEquals(SESSION, reopened)
    }

    @Test
    fun theTokenIsNotInTheFileInPlaintext() = runBlocking {
        store().save(SESSION)

        val text = String(file.readBytes(), Charsets.ISO_8859_1)

        assertTrue("the data file was written", text.isNotEmpty())
        assertFalse("the token must not be readable on disk", text.contains(SESSION.sessionToken))
        assertTrue("the non-secret account summary may be readable", text.contains("octocat"))
    }

    @Test
    fun aSessionSealedWithAnotherKeyReadsAsAbsent() = runBlocking {
        store().save(SESSION)
        closeStores()

        val other = store(AesGcmSecretCipher(OtherSoftwareSecretKeys()))

        assertNull(other.load())
        assertNull("nothing is served from a session that cannot be unsealed", other.session.first())
        assertTrue(other.hasSession())
    }

    @Test
    fun clearDropsEverything() = runBlocking {
        val store = store()
        store.save(SESSION)

        store.clear()

        assertNull(store.load())
        assertFalse(store.hasSession())
    }

    @Test
    fun theTokenNeverAppearsInToString() {
        val text = SESSION.toString()

        assertFalse(text.contains("tcs_0123456789abcdef"))
        assertTrue(text.contains("octocat"))
        assertTrue(text.contains("expiresAtMs"))
    }

    @Test
    fun expiryIsThirtyDaysFromTheSaveAndIsHonoured() = runBlocking {
        val store = store()
        store.save(SESSION)

        assertFalse(store.isExpired(NOW_MS + 29L * 24 * 60 * 60 * 1000))
        assertTrue(store.isExpired(NOW_MS + 31L * 24 * 60 * 60 * 1000))
        assertEquals(NOW_MS + StoredConnectSession.TOKEN_LIFETIME_MS, SESSION.expiresAtMs)
    }

    private companion object {
        const val NOW_MS = 1_700_000_000_000L

        val SESSION =
            StoredConnectSession.of(
                connectUrl = "https://connect.usetroupe.dev",
                sessionToken = "tcs_0123456789abcdef",
                issuerPublicSpki = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE-issuer",
                user = ConnectUser(githubUserId = 72639723, githubLogin = "octocat", avatarUrl = null),
                entitlement = ConnectEntitlement(plan = "pro", maxHosts = 15, activeHosts = 2),
                nowMs = NOW_MS,
            )
    }
}
