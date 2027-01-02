package dev.usetroupe.android.feature.chat.files

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Search, Git history and commit detail at the mockup's 412x915 dp phone viewport (`f-search`, `f-history`, `f-commit`). */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class GitScreensScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/files/$name.png")
    }

    @Test
    fun searchDark() = capture("f_search_dark") { FileSearchScreen(GitSamples.search, onEvent = {}) }

    @Test
    fun searchLight() = capture("f_search_light", dark = false) { FileSearchScreen(GitSamples.search, onEvent = {}) }

    @Test
    fun searchEmptyDark() = capture("f_search_empty_dark") { FileSearchScreen(GitSamples.searchEmpty, onEvent = {}) }

    @Test
    fun historyDark() = capture("f_history_dark") { HistoryScreen(GitSamples.history, onEvent = {}) }

    @Test
    fun historyLight() = capture("f_history_light", dark = false) { HistoryScreen(GitSamples.history, onEvent = {}) }

    @Test
    fun historyEmptyDark() = capture("f_history_empty_dark") { HistoryScreen(GitSamples.historyEmpty, onEvent = {}) }

    @Test
    fun commitDark() = capture("f_commit_dark") { CommitScreen(GitSamples.commit, onEvent = {}) }

    /** The page's own parts have keys in the same list as the files. */
    @Test
    fun commitWithFilesNamedLikeThePartsOfThePage() {
        val names = listOf("subject", "body", "meta", "files-label", "end")
        val files = names.map { CommitFileUi(it, null, it, "", ChangedFileStatus.Modified, 1, 0) }
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { CommitScreen(GitSamples.commit.copy(files = files, expanded = null, expandedLines = null), onEvent = {}) } }
        names.forEach { composeRule.onNodeWithText(it).assertExists() }
    }

    @Test
    fun commitLight() = capture("f_commit_light", dark = false) { CommitScreen(GitSamples.commit, onEvent = {}) }
}
