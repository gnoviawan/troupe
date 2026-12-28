package dev.usetroupe.android.ui

import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.feature.chat.files.FileBody
import dev.usetroupe.android.feature.chat.files.FileViewEvent
import dev.usetroupe.android.feature.chat.files.FileViewScreen
import dev.usetroupe.android.feature.chat.files.FileViewUiState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The question on the way out of the editor, pressed: what each of its buttons does to the file and to the text. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class EditorQuestionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val path = "/src/troupe-web/notes.txt"
    private val computer = FakeWorkspaceApi(files = mapOf("notes.txt" to "old words"))
    private val onDisk get() = computer.disk.getValue("notes.txt")
    private var shown: FileViewUiState? = null

    @Before
    fun writeAndGoBack() {
        val vm = FilesViewModel(FakeSessions(FakeWorkspace(files = computer)), clock = { 0L })
        vm.open()
        composeRule.setContent {
            val state by remember { vm.file(path) }.collectAsState(null)
            shown = state
            TroupeTheme(dark = true, reducedMotion = true) {
                state?.let { FileViewScreen(it, onEvent = { event -> vm.onFile(path, event) }) }
            }
        }
        composeRule.waitForIdle()
        vm.onFile(path, FileViewEvent.Edit)
        vm.onFile(path, FileViewEvent.Draft("new words"))
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.onNodeWithText("Save changes to notes.txt?").assertExists()
    }

    /** The page's own Save is behind the question. */
    private fun press(button: String) {
        composeRule.onAllNodesWithText(button).onLast().performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Save changes to notes.txt?").assertDoesNotExist()
    }

    @Test
    fun saveWritesTheFileAndCloses() {
        press("Save")
        assertEquals("new words", onDisk)
        assertNull(shown?.editor)
        assertEquals("new words", (shown?.body as FileBody.Text).text)
    }

    @Test
    fun discardLeavesTheFileAndCloses() {
        press("Discard")
        assertEquals("old words", onDisk)
        assertNull(shown?.editor)
        assertEquals("old words", (shown?.body as FileBody.Text).text)
    }

    @Test
    fun cancelLeavesTheFileAndKeepsTheText() {
        press("Cancel")
        assertEquals("old words", onDisk)
        assertEquals("new words", shown?.editor?.draft)
    }
}
