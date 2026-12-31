package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.domain.HostSnapshot
import dev.usetroupe.android.core.model.ProjectList
import kotlin.coroutines.EmptyCoroutineContext
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class HostSnapshotFilesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private fun files() = HostSnapshotFiles(folder.root.toOkioPath(), EmptyCoroutineContext)
    private val snapshot = HostSnapshot(sessions = emptyList(), projects = ProjectList(emptyList()))

    @Test
    fun aComputersListIsThereAfterTheAppStartsAgain() = runTest {
        files().save("computer/../1", snapshot)
        assertEquals(snapshot, files().load("computer/../1"))
        assertNull(files().load("computer 2"))
    }

    @Test
    fun aFileItCannotReadIsNoList() = runTest {
        files().save("one", snapshot)
        folder.root.listFiles()!!.single().writeText("{\"sessions\":")
        assertNull(files().load("one"))
    }

    @Test
    fun aRemovedComputerLeavesNothingBehind() = runTest {
        files().save("one", snapshot)
        files().save("two", snapshot)
        files().keepOnly(listOf("two"))
        assertNull(files().load("one"))
        assertEquals(snapshot, files().load("two"))
        assertEquals(1, folder.root.listFiles()!!.size)
    }
}
