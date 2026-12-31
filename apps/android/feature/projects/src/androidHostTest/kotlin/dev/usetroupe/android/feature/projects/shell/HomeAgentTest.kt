package dev.usetroupe.android.feature.projects.shell

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Every chat on Home shows whose agent works in it, however Home is laid out. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h1600dp-xxhdpi")
class HomeAgentTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun show(input: HomeInput) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) {
            HomeScreen(
                scope = ScopeUi("All chats", "Studio"),
                home = HomeSamples.home(input),
                onEvent = {},
                onAnswer = { _, _, _ -> },
                composer = {},
                accountInitials = "OC",
                tabBar = {},
            )
        }
    }

    private fun row(title: String): SemanticsNodeInteraction = composeRule.onAllNodes(
        SemanticsMatcher("the row of $title") { node ->
            node.config.getOrNull(SemanticsProperties.ContentDescription)?.firstOrNull()?.startsWith("$title,") == true
        },
    ).onFirst()

    private fun assertMark(title: String, agent: String, ink: Color) {
        val row = row(title)
        val said = row.fetchSemanticsNode().config[SemanticsProperties.ContentDescription].single()
        assertTrue("a screen reader says the agent: $said", ", $agent" in said)
        val pixels = row.captureToImage().toPixelMap()
        val drawn = (0 until pixels.height).sumOf { y -> (0 until pixels.width).count { x -> pixels[x, y].isNearly(ink) } }
        assertTrue("$title has the mark of $agent: $drawn pixels", drawn > 100)
    }

    private fun Color.isNearly(other: Color) = maxOf(abs(red - other.red), abs(green - other.green), abs(blue - other.blue)) < 0.03f

    @Test
    fun aRowThatWaitsWorksOrRestsHasTheMarkOfItsAgent() {
        show(HomeSamples.input())
        listOf("Clean up the build cache", "Billing webhook retries", "Add dark mode to settings", "Quick question about regex", "Search is slow on big folders")
            .forEach { assertMark(it, "Claude Code", CLAUDE) }
    }

    @Test
    fun aRowOfOneLineHasItInFrontOfTheTitleAndStaysAsHigh() {
        show(HomeSamples.byProject)
        assertMark("Add dark mode to settings", "Claude Code", CLAUDE)
        row("Add dark mode to settings").assertHeightIsEqualTo(44.dp)
    }

    @Test
    fun aRowOfTheShownProjectWithNothingToSayStaysOneLine() {
        val quiet = HomeSamples.chat("quiet", "Sort the imports", "troupe-web", RowStatus.Idle, 3_600_000)
        show(HomeSamples.input(listOf(quiet), emptyMap()).copy(filter = ChatFilter.Project("troupe-web")))
        assertMark("Sort the imports", "Claude Code", CLAUDE)
        row("Sort the imports").assertHeightIsEqualTo(44.dp)
    }

    @Test
    @Config(qualifiers = "w360dp-h915dp-xxhdpi")
    fun narrow() {
        show(HomeSamples.input())
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/home_agents_360.png")
        assertMark("Pick the footer for signup", "Claude Code", CLAUDE)
    }

    @Test
    fun aChatWithoutAnAgentSaysNone() {
        val row = ChatRowUi(id = "a", title = "Old chat", place = "troupe-web", time = "now")
        assertEquals("Old chat, troupe-web, now", row.label)
    }

    private companion object {
        /** Its brand in the dark theme (`agent-icons/acp/troupe.json`). */
        val CLAUDE = Color(0xFFD97757)
    }
}
