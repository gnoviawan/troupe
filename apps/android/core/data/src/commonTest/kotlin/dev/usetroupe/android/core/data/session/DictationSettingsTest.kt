package dev.usetroupe.android.core.data.session

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.emptyPreferences
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlin.test.Test
import kotlin.test.assertEquals

class DictationSettingsTest {
    /** A preferences file whose write waits for [disk]. */
    private class SlowStore : DataStore<Preferences> {
        val disk = CompletableDeferred<Unit>()
        override val data = MutableStateFlow(emptyPreferences())

        override suspend fun updateData(transform: suspend (t: Preferences) -> Preferences): Preferences {
            disk.await()
            return transform(data.value).also { data.value = it }
        }
    }

    @Test
    fun aPickedLanguageIsKeptWhenTheScreenClosesDuringTheWrite() = runTest {
        val store = SlowStore()
        val settings = DataStoreDictationSettings.load(store)
        val screen = launch(start = CoroutineStart.UNDISPATCHED) { settings.setLanguage("id-ID") }
        screen.cancel()
        store.disk.complete(Unit)
        screen.join()
        assertEquals("id-ID", DataStoreDictationSettings.load(store).language.value)
    }
}
