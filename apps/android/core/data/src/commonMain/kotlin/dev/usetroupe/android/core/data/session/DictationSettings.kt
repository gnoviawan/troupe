package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.stringPreferencesKey
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext

/** The language the user dictates in. Not secret, not synced. */
interface DictationSettings {
    /** The BCP 47 tag the user picked last (`id-ID`); null until then: the phone's own language counts. */
    val language: StateFlow<String?>

    /** [language] holds [tag] at once; the write to disk follows. */
    suspend fun setLanguage(tag: String)
}

class InMemoryDictationSettings(language: String? = null) : DictationSettings {
    private val current = MutableStateFlow(language)
    override val language: StateFlow<String?> = current.asStateFlow()

    override suspend fun setLanguage(tag: String) {
        current.value = tag
    }
}

/** [DictationSettings] in the settings preferences file. */
class DataStoreDictationSettings private constructor(
    private val dataStore: DataStore<Preferences>,
    initial: String?,
) : DictationSettings {
    private val current = MutableStateFlow(initial)
    override val language: StateFlow<String?> = current.asStateFlow()

    override suspend fun setLanguage(tag: String) {
        current.value = tag
        // The screen that asked can close before the write is done.
        withContext(NonCancellable) { dataStore.edit { it[KEY_DICTATION_LANGUAGE] = tag } }
    }

    companion object {
        private val KEY_DICTATION_LANGUAGE = stringPreferencesKey("dictation_language")

        suspend fun load(dataStore: DataStore<Preferences>): DataStoreDictationSettings =
            DataStoreDictationSettings(dataStore, dataStore.data.first()[KEY_DICTATION_LANGUAGE])
    }
}
