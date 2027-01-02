package dev.usetroupe.android.core.data.session

import android.content.Context
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import androidx.datastore.preferences.core.Preferences
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/**
 * The process-wide `DataStore` instances for this module.
 *
 * DataStore throws when two live instances open the same file, so creation is serialized and
 * cached. Files live in `files/datastore/`, which the backup rules exclude
 * (`res/xml/data_extraction_rules.xml`).
 */
object TroupeDataStores {
    /** The encrypted Connect session (`ConnectSessionStore`). */
    const val CONNECT_SESSION = "connect_session"

    /** The install id (`InstallIdStore`). Not a secret. */
    const val IDENTITY = "identity"

    /** User settings (`ConnectionSettings`). Not secret. */
    const val SETTINGS = "settings"

    /** What the phone notifies about, and its registration for each computer (`PushSettings`). */
    const val PUSH = "push"

    private val lock = Any()
    private val stores = mutableMapOf<String, DataStore<Preferences>>()
    private val scope = CoroutineScope(Dispatchers.IO + SupervisorJob())

    /** The store named [name] under [context]'s `files/datastore`, one instance per process. */
    fun preferences(context: Context, name: String): DataStore<Preferences> = synchronized(lock) {
        stores.getOrPut(name) {
            val file = fileFor(context.applicationContext, name)
            PreferenceDataStoreFactory.create(scope = scope, produceFile = { file })
        }
    }

    /** `files/datastore/<name>.preferences_pb`, with its directory created. */
    fun fileFor(context: Context, name: String): File {
        val directory = File(context.applicationContext.filesDir, DATASTORE_DIRECTORY)
        directory.mkdirs()
        return File(directory, "$name.preferences_pb")
    }

    private const val DATASTORE_DIRECTORY = "datastore"
}
