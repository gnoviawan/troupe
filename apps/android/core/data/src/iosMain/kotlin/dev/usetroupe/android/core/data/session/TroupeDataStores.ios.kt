package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import dev.usetroupe.android.core.data.appDataDirectory
import dev.usetroupe.android.core.data.crypto.DEVICE_KEY_ALIAS_PREFIX
import dev.usetroupe.android.core.data.crypto.KeychainKeys
import dev.usetroupe.android.core.data.crypto.KeychainSecretCipher
import dev.usetroupe.android.core.data.identity.InstallIdStore
import dev.usetroupe.android.core.data.randomUuid
import kotlinx.atomicfu.locks.SynchronizedObject
import kotlinx.atomicfu.locks.synchronized
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.IO
import kotlinx.coroutines.SupervisorJob
import okio.Path.Companion.toPath
import platform.Foundation.NSFileManager

/**
 * The process-wide `DataStore` instances on iOS: the same file names as Android, under
 * `appDataDirectory()/datastore`. DataStore throws when two live instances open the same file,
 * so creation is serialized and cached per path.
 */
object TroupeDataStores {
    const val CONNECT_SESSION = "connect_session"
    const val IDENTITY = "identity"
    const val SETTINGS = "settings"

    private val lock = SynchronizedObject()
    private val stores = mutableMapOf<String, DataStore<Preferences>>()
    private val scope = CoroutineScope(Dispatchers.IO + SupervisorJob())

    /** The store named [name] under [directory]`/datastore`, one instance per process. */
    fun preferences(name: String, directory: String = appDataDirectory()): DataStore<Preferences> {
        val folder = "$directory/$DATASTORE_DIRECTORY"
        val path = "$folder/$name.preferences_pb"
        return synchronized(lock) {
            stores.getOrPut(path) {
                NSFileManager.defaultManager.createDirectoryAtPath(
                    folder,
                    withIntermediateDirectories = true,
                    attributes = null,
                    error = null,
                )
                PreferenceDataStoreFactory.createWithPath(scope = scope, produceFile = { path.toPath() })
            }
        }
    }

    private const val DATASTORE_DIRECTORY = "datastore"
}

/** The app's Connect session store, sealed by the Keychain cipher. */
fun ConnectSessionStore.Companion.create(): ConnectSessionStore =
    ConnectSessionStore(
        dataStore = TroupeDataStores.preferences(TroupeDataStores.CONNECT_SESSION),
        cipher = KeychainSecretCipher(),
    )

suspend fun DataStoreAppearanceSettings.Companion.create(): DataStoreAppearanceSettings =
    load(TroupeDataStores.preferences(TroupeDataStores.SETTINGS))

suspend fun DataStoreConnectionSettings.Companion.create(): DataStoreConnectionSettings =
    load(TroupeDataStores.preferences(TroupeDataStores.SETTINGS))

/**
 * The install id store. Keychain items outlive an uninstall but the app container does not, so
 * minting an id (no id stored means a fresh install) first deletes the keys an earlier install
 * left: a host that sees the new install id must also see a new device key. The app resolves
 * the install id at launch, before anything signs or seals.
 */
fun InstallIdStore.Companion.create(): InstallIdStore =
    InstallIdStore(TroupeDataStores.preferences(TroupeDataStores.IDENTITY), mint = ::mintFreshInstall)

internal fun mintFreshInstall(): String {
    KeychainKeys.deleteAll(DEVICE_KEY_ALIAS_PREFIX)
    KeychainKeys.delete(KeychainSecretCipher.DEFAULT_TAG)
    return randomUuid()
}
