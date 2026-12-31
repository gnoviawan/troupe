package dev.usetroupe.android

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.ToolCallContent
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeMediaHost
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.session.LinkState
import java.io.ByteArrayOutputStream
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A picture an agent names by its path, through the whole app: read from its folder on the computer, drawn, and opened. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class AgentPictureTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val host = FakeMediaHost()
    private lateinit var sessions: FakeSessions

    /** Opens the chat with [items] on a computer that has a picture at [path], and nothing else. */
    private fun open(items: List<TranscriptItem>, path: String, link: LinkState = LinkState.Connected(write = true)): AppRoutesScreenshotTest.App {
        host.files[path] = picture()
        val ws = FakeWorkspace().apply {
            media = host.api
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, WorkFixtures.transcript().copy(items = items))
        }
        sessions = FakeSessions(ws, link)
        val app = AppRoutesScreenshotTest.App(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
            sessions,
            LastPlace(hostId = Fixtures.HOST_A, chatId = WorkFixtures.CHAT),
        )
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalMediaLoader provides app.vms.chat.mediaLoader) {
                    TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
                }
            }
        }
        composeRule.waitForIdle()
        return app
    }

    private fun picture(): ByteArray {
        val bitmap = Bitmap.createBitmap(480, 300, Bitmap.Config.ARGB_8888)
        val paint = Paint().apply { shader = LinearGradient(0f, 0f, 480f, 300f, 0xFF3F8F6F.toInt(), 0xFFE0A050.toInt(), Shader.TileMode.CLAMP) }
        Canvas(bitmap).drawRect(0f, 0f, 480f, 300f, paint)
        return ByteArrayOutputStream().also { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Waits until the computer was asked for [path] and what it sent is on screen. The file is read on a real thread. */
    private fun drawn(path: String, name: String) {
        composeRule.waitUntil(20_000) {
            composeRule.waitForIdle()
            host.asked.any { it.first == path }
        }
        repeat(20) {
            Thread.sleep(25)
            composeRule.waitForIdle()
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private val task = WorkFixtures.items.first()
    private val answer = WorkFixtures.items.filterIsInstance<TranscriptItem.AssistantText>().last()
    private val run = WorkFixtures.items.first { it is TranscriptItem.ToolCall && it.toolCallId == "run-1" } as TranscriptItem.ToolCall
    private val dispatch = WorkFixtures.items.first { it is TranscriptItem.ToolCall && it.toolCallId == WorkFixtures.DISPATCH } as TranscriptItem.ToolCall

    @Test
    fun `a picture by its path shows and opens`() {
        open(listOf(task, answer.copy(text = "Here it is:\n\n![Sales chart](charts/sales.png)")), "/src/troupe-web/charts/sales.png")
        drawn("/src/troupe-web/charts/sales.png", "V57-app-reply-dark")
        composeRule.onNodeWithContentDescription("Sales chart").assertIsDisplayed().performClick()
        composeRule.onNodeWithContentDescription("Save").assertIsDisplayed()
        drawn("/src/troupe-web/charts/sales.png", "V57-app-viewer-dark")
    }

    @Test
    fun `a picture of a computer that is away says so and comes with the connection`() {
        val file = "charts/${System.nanoTime()}.png"
        val path = "/src/troupe-web/$file"
        open(listOf(task, answer.copy(text = "Here it is:\n\n![Sales chart]($file)")), path, LinkState.Reconnecting(1))
        val why = hasContentDescription("Sales chart shows here once this computer is connected")
        composeRule.waitUntil(20_000) {
            composeRule.mainClock.advanceTimeBy(200)
            composeRule.waitForIdle()
            composeRule.onAllNodes(why).fetchSemanticsNodes().isNotEmpty()
        }
        assertEquals("nothing is asked", 0, host.asked.size)
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/V57b-app-away-dark.png")

        sessions.setLink(LinkState.Connected(write = true))
        drawn(path, "V57b-app-back-dark")
        composeRule.onNodeWithContentDescription("Sales chart").assertIsDisplayed()
    }

    @Test
    fun `a picture a step gave back shows when the step is opened`() {
        val shot = ContentBlock.ResourceLink("file:///src/troupe-web/shots/settings.png", "settings.png", mimeType = "image/png")
        open(listOf(task, run.copy(content = run.content + ToolCallContent.Content(shot)), answer), "/src/troupe-web/shots/settings.png")
        composeRule.onNodeWithText("Worked", substring = true).performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Ran 1 command", substring = true).performClick()
        composeRule.waitForIdle()
        composeRule.onNode(hasContentDescription("bun test", substring = true) and hasClickAction()).performClick()
        drawn("/src/troupe-web/shots/settings.png", "V57-app-step-dark")
        composeRule.onNodeWithContentDescription("settings.png").assertIsDisplayed()
    }

    /** A subagent with a worktree of its own names its files from there, not from the chat's folder. */
    @Test
    fun `a subagent's picture comes from its own folder`() {
        val record = WorkFixtures.subagentMeta().jsonObject.getValue("termul/subagent").jsonObject
        val own = buildJsonObject {
            put("mode", "worktree")
            put("path", "/src/worktrees/contrast")
        }
        val meta = JsonObject(mapOf("termul/subagent" to JsonObject(record + ("workspace" to own))))
        val app = open(listOf(task, dispatch.copy(meta = meta, subagentText = "Checked:\n\n![Contrast](contrast.png)"), answer), "/src/worktrees/contrast/contrast.png")
        app.vms.chat.onWork(WorkEvent.OpenSubagent(WorkFixtures.DISPATCH, listOf(WorkFixtures.DISPATCH)))
        composeRule.waitForIdle()
        drawn("/src/worktrees/contrast/contrast.png", "V57-app-subagent-dark")
        composeRule.onNodeWithContentDescription("Contrast").assertIsDisplayed()
    }
}
