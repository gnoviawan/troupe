package dev.usetroupe.android.nav

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import java.io.File
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AppStateStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    /** "New chat" in another project saves the project and shows Home, which forgets the chat. */
    @Test
    fun twoChangesAtOnceBothCount() = runTest {
        val store = AppStateStore(PreferenceDataStoreFactory.create(scope = backgroundScope) { File(folder.root, "app_state.preferences_pb") })
        store.change { LastPlace("studio", "alpha", "c1") }
        joinAll(
            launch { store.change { it.copy(projectId = "beta") } },
            launch { store.change { it.copy(chatId = null) } },
        )
        assertEquals(LastPlace("studio", "beta", null), store.load())
    }
}
