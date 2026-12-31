package dev.usetroupe.android

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.data.domain.ProjectIcon
import dev.usetroupe.android.core.design.LocalProjectLooks
import dev.usetroupe.android.core.design.ProjectTile
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.ui.HostProjectLooks
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a computer says about the icon of a project reaches the rows that show the project. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ProjectIconsOfTheAppTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val orange = ProjectIcon("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'><rect width='32' height='32' fill='#ff6600'/></svg>")

    private fun computer(id: String, icon: ProjectIcon?) = FakeWorkspace(hostId = id).apply { icons["p-api"] = MutableStateFlow(icon) }

    /** Icons are drawn off the main thread. */
    private fun drawn() = repeat(3) {
        composeRule.waitForIdle()
        Thread.sleep(100)
    }

    private fun SemanticsNodeInteraction.orange(): Int {
        val pixels = captureToImage().toPixelMap()
        return (0 until pixels.height).sumOf { y -> (0 until pixels.width).count { x -> pixels[x, y] == Color(0xFFFF6600) } }
    }

    @Test
    fun theSheetBehindTheHeaderShowsIt() {
        val studio = computer(Fixtures.HOST_A, orange)
        val app = AppRoutesScreenshotTest.App(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true), FakeSessions(studio))
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) { TroupeApp(vms = app.vms, lastChat = { null }, phone = QuietPhone, onExit = {}) }
        }
        composeRule.waitForIdle()
        composeRule.onNode(hasContentDescription("Studio", substring = true) and hasContentDescription("Change", substring = true) and hasClickAction()).performClick()
        drawn()
        fun row(project: String) = composeRule.onNode(hasText(project) and isSelectable())
        assertTrue(row("billing-api").orange() > 1_000)
        assertEquals(0, row("troupe-web").orange())

        studio.icons.getValue("p-api").value = null
        drawn()
        assertEquals("removed on another device", 0, row("billing-api").orange())
    }

    @Test
    fun aProjectOfAnotherComputerDoesNotGetIt() {
        var shown by mutableStateOf(computer(Fixtures.HOST_A, orange))
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Column {
                    BasicText(shown.hostId)
                    CompositionLocalProvider(LocalProjectLooks provides HostProjectLooks(shown)) { Box(Modifier.testTag("tile")) { ProjectTile("p-api", "billing-api") } }
                }
            }
        }
        drawn()
        assertTrue(composeRule.onNodeWithTag("tile").orange() > 1_000)

        composeRule.mainClock.autoAdvance = false
        shown = computer(Fixtures.HOST_B, null)
        Snapshot.sendApplyNotifications()
        // The write is composed a frame or more later. The name comes with the tile, in the same composition.
        val frames = generateSequence(1) { it + 1 }.take(10).first {
            composeRule.mainClock.advanceTimeByFrame()
            composeRule.onAllNodesWithText(Fixtures.HOST_B).fetchSemanticsNodes().isNotEmpty()
        }
        assertEquals("orange in the first frame of the other computer, $frames after the change", 0, composeRule.onNodeWithTag("tile").orange())

        composeRule.mainClock.autoAdvance = true
        drawn()
        assertEquals(0, composeRule.onNodeWithTag("tile").orange())
    }
}
