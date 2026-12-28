package dev.usetroupe.android

import android.graphics.Bitmap
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeMediaHost
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.notifications.NoticeTaps
import java.io.ByteArrayOutputStream
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A picture an agent names by its path, through the whole app: from the chat's folder on the computer into the viewer. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class AgentPictureTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val host = FakeMediaHost()
    private val ws = FakeWorkspace().apply {
        media = host.api
        live("c2")
        val model = Fixtures.transcript("c2")
        val answer = model.items.last() as TranscriptItem.AssistantText
        transcript("c2", model.copy(items = model.items.dropLast(1) + answer.copy(text = "Here it is:\n\n![Sales chart](charts/sales.png)")))
    }

    @Test
    fun `a picture by its path shows and opens`() {
        host.files["/src/troupe-web/charts/sales.png"] = ByteArrayOutputStream().also {
            Bitmap.createBitmap(320, 200, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it)
        }.toByteArray()
        val app = AppRoutesScreenshotTest.App(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true), FakeSessions(ws))
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides app.vms.chat.mediaLoader) {
                    TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, onOpenUrl = {}, onExit = {}, noticeTaps = NoticeTaps())
                }
            }
        }
        composeRule.waitForIdle()
        app.vms.shell.onEvent(ShellEvent.SelectChat("c2"))
        composeRule.waitUntil(10_000) { host.asked.isNotEmpty() }
        composeRule.onNodeWithContentDescription("Sales chart").assertIsDisplayed().performClick()
        composeRule.onNodeWithContentDescription("Save").assertIsDisplayed()
    }
}
