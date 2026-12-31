package dev.usetroupe.android.session

import dev.usetroupe.android.core.data.domain.ProjectIcon
import kotlin.coroutines.EmptyCoroutineContext
import kotlinx.coroutines.test.runTest
import okio.Path.Companion.toOkioPath
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ProjectIconFilesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private fun files() = ProjectIconFiles(folder.root.toOkioPath(), EmptyCoroutineContext)
    private val found = ProjectIcon("data:image/svg+xml;base64,Zm91bmQ=")
    private val picked = ProjectIcon("data:image/png;base64,cGlja2Vk", picked = true)

    @Test
    fun theIconsAreThereAfterTheAppStartsAgainEachWithItsComputer() = runTest {
        files().save("computer/../1", "../web", found)
        files().save("computer/../1", "docs", picked)
        files().save("computer 2", "../web", picked)
        assertEquals(mapOf("../web" to found, "docs" to picked), files().load("computer/../1"))
        assertEquals(mapOf("../web" to picked), files().load("computer 2"))
        assertEquals(emptyMap<String, ProjectIcon>(), files().load("computer 3"))
    }

    @Test
    fun anIconThatIsGoneAndAFileItCannotReadAreNoIcons() = runTest {
        files().save("one", "web", found)
        files().save("one", "web", null)
        assertEquals(emptyMap<String, ProjectIcon>(), files().load("one"))

        files().save("one", "docs", found)
        val file = folder.root.walk().single { it.isFile }
        files().save("one", "web", picked)
        listOf("", "{\"docs\":", "{\"docs\":{}}", "[1]", "\u0000").forEach {
            file.writeText(it)
            assertEquals("the others are there beside <$it>", mapOf("web" to picked), files().load("one"))
        }
    }

    @Test
    fun aRemovedComputerLeavesNothingBehind() = runTest {
        files().save("one", "web", found)
        files().save("two", "web", found)
        files().keepOnly(listOf("two"))
        assertEquals(emptyMap<String, ProjectIcon>(), files().load("one"))
        assertEquals(mapOf("web" to found), files().load("two"))
    }

    @Test
    fun anAnswerForARemovedComputerComesTooLate() = runTest {
        val files = files()
        files.save("one", "web", found)
        files.keepOnly(listOf("two"))
        files.save("one", "web", picked)
        files.save("two", "web", found)
        assertEquals(1, folder.root.listFiles()!!.size)
        assertEquals(mapOf("web" to found), files.load("two"))

        files.keepOnly(listOf("one", "two"))
        files.save("one", "web", picked)
        assertEquals("added again", mapOf("web" to picked), files.load("one"))
    }
}
