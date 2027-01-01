package dev.usetroupe.android.updates

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import dev.usetroupe.android.core.model.TroupeJson
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException

/** What the updater knows after the app was closed, or replaced by a newer one. */
@Serializable
internal data class Kept(
    val automatic: Boolean = true,
    /** When GitHub was last asked, and when it last answered. */
    val askedAt: Long = 0,
    val answeredAt: Long = 0,
    /** When a download last came to an end, good or bad. */
    val fetchedAt: Long = 0,
    /** What GitHub answered. */
    val release: Release? = null,
    /** The last version that was given to Android. */
    val tried: Long? = null,
    val failed: Failure? = null,
    val putAway: Long? = null,
) {
    /** The version [code] could not be installed, and that will not change by itself. */
    @Serializable
    data class Failure(val code: Long, val why: Update.Why)
}

internal class UpdateMemory(private val store: DataStore<Preferences>) {
    val kept: Flow<Kept> = store.data.map { it.kept() }

    suspend fun read(): Kept = kept.first()

    suspend fun change(change: (Kept) -> Kept) {
        store.edit { it[KEY] = TroupeJson.encodeToString(Kept.serializer(), change(it.kept())) }
    }

    private fun Preferences.kept(): Kept = try {
        this[KEY]?.let { TroupeJson.decodeFromString(Kept.serializer(), it) }
    } catch (_: SerializationException) {
        null
    } ?: Kept()

    private companion object {
        val KEY = stringPreferencesKey("updates")
    }
}
