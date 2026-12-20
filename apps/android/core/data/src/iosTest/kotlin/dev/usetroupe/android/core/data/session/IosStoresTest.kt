package dev.usetroupe.android.core.data.session

import dev.usetroupe.android.core.data.appDataDirectory
import dev.usetroupe.android.core.data.crypto.KeychainHostKeys
import dev.usetroupe.android.core.data.crypto.KeychainKeys
import dev.usetroupe.android.core.data.crypto.KeychainSecretCipher
import dev.usetroupe.android.core.data.identity.InstallIdStore
import dev.usetroupe.android.core.data.randomUuid
import dev.usetroupe.android.core.net.connect.ConnectEntitlement
import dev.usetroupe.android.core.net.connect.ConnectUser
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.runBlocking
import platform.Foundation.NSFileManager
import platform.Foundation.NSNumber
import platform.Foundation.NSURL
import platform.Foundation.NSURLIsExcludedFromBackupKey
import platform.Foundation.NSTemporaryDirectory

/** DataStore on an iOS file path, with the Connect session sealed by the Keychain cipher. */
class IosStoresTest {
    private val directory = NSTemporaryDirectory() + "troupe-stores-" + randomUuid()
    private val cipherTag = "test.secrets.${randomUuid()}"

    @AfterTest
    fun tearDown() {
        NSFileManager.defaultManager.removeItemAtPath(directory, error = null)
        KeychainKeys.delete(cipherTag)
    }

    @Test
    fun the_install_id_is_minted_once_and_persists() = runBlocking {
        val store = InstallIdStore(TroupeDataStores.preferences("identity-test", directory))
        val first = store.installId()
        assertEquals(36, first.length)
        assertEquals(first, store.installId())
        assertTrue(NSFileManager.defaultManager.fileExistsAtPath("$directory/datastore/identity-test.preferences_pb"))
    }

    @Test
    fun the_connect_session_round_trips_sealed() = runBlocking {
        val dataStore = TroupeDataStores.preferences("connect-test", directory)
        val store = ConnectSessionStore(dataStore = dataStore, cipher = KeychainSecretCipher(cipherTag), clock = { 1_000L })
        assertNull(store.load())
        val session = StoredConnectSession(
            connectUrl = "https://connect.example",
            sessionToken = "tcs_token",
            issuerPublicSpki = "issuer-spki",
            user = ConnectUser(githubUserId = 7, githubLogin = "octo"),
            entitlement = ConnectEntitlement(plan = "free", maxHosts = 1),
            savedAtMs = 1_000L,
            expiresAtMs = 2_000L,
        )
        store.save(session)
        assertEquals(session, store.load())
        assertTrue(store.hasSession())
        assertFalse(store.isExpired(1_500L))
        store.clear()
        assertNull(store.load())
    }

    @Test
    fun connection_settings_persist_across_loads() = runBlocking {
        val dataStore = TroupeDataStores.preferences("settings-test", directory)
        val settings = DataStoreConnectionSettings.load(dataStore)
        assertFalse(settings.allowCleartextDirect.value)
        settings.setAllowCleartextDirect(true)
        assertTrue(DataStoreConnectionSettings.load(dataStore).allowCleartextDirect.value)
    }
    @Test
    fun minting_a_fresh_install_id_drops_the_keys_an_earlier_install_left() {
        val hostKeys = KeychainHostKeys()
        val hostId = "earlier-install-${randomUuid()}"
        try {
            hostKeys.signer(hostId).publicSpki
            assertTrue(hostKeys.contains(hostId))
            assertEquals(36, mintFreshInstall().length)
            assertFalse(hostKeys.contains(hostId))
        } finally {
            hostKeys.delete(hostId)
        }
    }

    @Test
    fun the_app_data_directory_is_excluded_from_backup() {
        val path = appDataDirectory()
        val values = NSURL.fileURLWithPath(path).resourceValuesForKeys(listOf(NSURLIsExcludedFromBackupKey), error = null)
        val excluded = when (val value = values?.get(NSURLIsExcludedFromBackupKey)) {
            is Boolean -> value
            is NSNumber -> value.boolValue
            else -> false
        }
        assertTrue(excluded, "$path is excluded from backup")
    }
}
