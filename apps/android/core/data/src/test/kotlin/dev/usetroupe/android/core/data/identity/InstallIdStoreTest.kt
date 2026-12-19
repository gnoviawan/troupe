package dev.usetroupe.android.core.data.identity

import androidx.datastore.preferences.core.PreferenceDataStoreFactory
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The install id: minted once, stable across store instances, not a secret. */
class InstallIdStoreTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var file: File
    private val scopes = mutableListOf<CoroutineScope>()

    @After
    fun tearDown() {
        closeStores()
    }

    /**
     * Closes every store opened over [file]. DataStore refuses two live instances on one file,
     * so a reopen must wait for the first instance's scope to deregister the path.
     */
    private fun closeStores() {
        val open = scopes.toList()
        scopes.clear()
        runBlocking { open.forEach { it.coroutineContext.job.cancelAndJoin() } }
    }

    private fun store(): InstallIdStore {
        file = File(folder.root, "identity.preferences_pb")
        val scope = CoroutineScope(Dispatchers.IO + SupervisorJob())
        scopes += scope
        return InstallIdStore(PreferenceDataStoreFactory.create(scope = scope, produceFile = { file }))
    }

    @Test
    fun theFirstCallMintsAUuidAndLaterCallsKeepIt() = runBlocking {
        val store = store()
        assertNull(store.installId.first())

        val first = store.installId()

        assertEquals(first, UUID.fromString(first).toString())
        assertEquals(first, store.installId())
        assertEquals(first, store.installId.first())
    }

    @Test
    fun theIdSurvivesANewStoreOverTheSameFile() = runBlocking {
        val minted = store().installId()
        closeStores()

        assertEquals(minted, store().installId())
    }

    @Test
    fun concurrentCallersAgreeOnOneId() = runBlocking {
        val store = store()

        val ids = List(4) { store.installId() }.toSet()

        assertEquals(1, ids.size)
        assertNotNull(ids.single())
    }
}
