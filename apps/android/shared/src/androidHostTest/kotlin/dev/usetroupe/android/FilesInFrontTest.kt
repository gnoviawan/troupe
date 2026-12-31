package dev.usetroupe.android

import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.usetroupe.android.core.data.workspace.GitDiffStat
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.nav.TroupeApp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class FilesInFrontTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val owner = object : LifecycleOwner {
        override val lifecycle = LifecycleRegistry(this)
    }

    @Test
    fun theFolderIsReadAgainOnlyOnceTheAppIsInFront() {
        val ws = FakeWorkspace()
        var reads = 0
        ws.files.beforeStatus = { reads += 1 }
        val app = AppRoutesScreenshotTest.App(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true), FakeSessions(ws))
        owner.lifecycle.currentState = Lifecycle.State.RESUMED
        composeRule.setContent {
            CompositionLocalProvider(LocalLifecycleOwner provides owner) {
                TroupeTheme(dark = true, reducedMotion = true) {
                    TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
                }
            }
        }
        composeRule.waitForIdle()
        composeRule.onNode(hasContentDescription("Files") and hasClickAction()).performClick()
        composeRule.waitForIdle()
        val inFront = reads

        composeRule.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.CREATED }
        ws.files.disk["notes.md"] = "from an agent"
        ws.changes.getValue(ws.files.root).value = GitDiffStat(1, 0, emptyMap(), ws.files.root)
        composeRule.waitForIdle()
        assertEquals(inFront, reads)

        composeRule.runOnIdle { owner.lifecycle.currentState = Lifecycle.State.RESUMED }
        composeRule.onNodeWithText("notes.md").assertIsDisplayed()
    }
}
