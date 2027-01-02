package dev.usetroupe.android.feature.projects.files

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ScopeUi
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What a person and a screen reader get from the Files tab, and what a tap sends. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class FilesScreenTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<FilesEvent>()

    private fun show(state: FilesUiState, fontScale: Float = 1f) = composeRule.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
            TroupeTheme(dark = true, reducedMotion = true) {
                FilesScreen(state, ScopeUi("troupe-web", "Studio", branch = "main"), onEvent = { events += it }, tabBar = {})
            }
        }
    }

    private fun box(file: String) = composeRule.onNodeWithContentDescription("$file in the commit")

    private fun ticked(state: ToggleableState) = SemanticsMatcher.expectValue(SemanticsProperties.ToggleableState, state)

    @Test
    fun `a file at the top of the repository may have any name`() {
        val state = FilesSamples.staged()
        show(state.copy(changes = state.changes.copy(rows = state.changes.rows + state.changes.rows.first().copy(path = "count", name = "count", dir = ""))))
        composeRule.onNodeWithText("count").assertIsDisplayed()
    }

    @Test
    fun `a tick box is 48 dp and says its state, and the row beside it opens the diff`() {
        val state = FilesSamples.staged()
        show(state)
        composeRule.onNodeWithText("3 of 5 in the commit").assertIsDisplayed()
        box("settings.tsx").assert(ticked(ToggleableState.Indeterminate)).assertHeightIsAtLeast(48.dp).assertWidthIsAtLeast(48.dp)
        box("theme.css").assert(ticked(ToggleableState.On))
        box("toggle.tsx").assert(ticked(ToggleableState.Off)).performClick()
        composeRule.onNodeWithContentDescription("settings.tsx, Modified, in src/pages, 40 lines added, 2 lines removed, staged in part").performClick()
        assertEquals(
            listOf(FilesEvent.TickFile(state.changes.rows[3]), FilesEvent.OpenChange(state.changes.rows[0])),
            events.toList(),
        )
    }

    @Test
    fun `a project without a folder says so on both pages and offers another project`() {
        var state by mutableStateOf(FilesSamples.noFolder())
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                FilesScreen(state, ScopeUi("troupe-web", "Studio", branch = "main"), onEvent = { events += it }, tabBar = {})
            }
        }
        for (segment in listOf(null, FilesSegment.Changes, FilesSegment.Files)) {
            state = state.copy(segment = segment)
            composeRule.onNodeWithText("This project has no folder on Studio.").assertIsDisplayed()
            composeRule.onNodeWithText("No project").assertDoesNotExist()
        }
        composeRule.onNodeWithText("Choose another project").performClick()
        assertEquals(listOf<FilesEvent>(FilesEvent.OpenProjects), events.toList())
    }

    @Test
    fun `a nested repository cannot be ticked`() {
        show(FilesSamples.staged())
        box("icons").assertIsNotEnabled()
    }

    @Test
    fun `a renamed file cannot be left out and says why`() {
        show(FilesSamples.staged())
        box("primary-button.tsx").assert(ticked(ToggleableState.On)).assertIsNotEnabled()
        composeRule.onNodeWithContentDescription("primary-button.tsx, Renamed, in src/ui, old and new name go in together").assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun `a row with a note keeps its folder at a large text size`() {
        show(FilesSamples.staged(), fontScale = 1.5f)
        composeRule.onNodeWithText("staged in part", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithText("src/pages", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun `a name for a new branch goes on behind what was typed`() {
        val state = FilesSamples.branchSheet()
        val sheet = state.changes.branchSheet?.copy(creating = true, newName = "fix")
        show(state.copy(changes = state.changes.copy(branchSheet = sheet)))
        composeRule.onNodeWithContentDescription("New branch name").performTextInput("-login")
        assertEquals(listOf<FilesEvent>(FilesEvent.NewBranchName("fix-login")), events.toList())
    }

    @Test
    fun `the field sends every word and the button commits`() {
        show(FilesSamples.changes())
        composeRule.onNodeWithContentDescription("Commit message").performTextInput("!")
        composeRule.onNodeWithText("Commit").assertIsEnabled().performClick()
        assertEquals(listOf(FilesEvent.Message("Add dark mode to settings!"), FilesEvent.Commit), events.toList())
    }

    @Test
    fun `a computer that is away leaves what was read and turns every action off`() {
        show(FilesSamples.away())
        composeRule.onNodeWithText("settings.tsx", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("You can commit and push when Studio is back.").assertIsDisplayed()
        composeRule.onNodeWithText("Commit").assertIsNotEnabled()
        box("theme.css").assertIsNotEnabled()
        composeRule.onNodeWithText("All").assertDoesNotExist()
        composeRule.onNodeWithText("None").assertDoesNotExist()
    }

    @Test
    fun `a refused push says why and has the way to the terminal`() {
        show(FilesSamples.pushRejected())
        composeRule.onNodeWithText("Origin has commits that main does not have. Pull them on Studio, then push again.").assertIsDisplayed()
        composeRule.onNodeWithText("Open Terminal").performClick()
        composeRule.onNodeWithText("Push 1").performClick()
        assertEquals(listOf(FilesEvent.Help(GitHelp.Terminal), FilesEvent.Push), events.toList())
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xxhdpi")
    fun `a long refusal does not push the button off a small screen`() {
        show(FilesSamples.commitRefused().let { it.copy(changes = it.changes.copy(trouble = GitTrouble("line\n".repeat(60)))) })
        composeRule.onNodeWithText("Commit").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Commit message").assertIsDisplayed()
    }
}
