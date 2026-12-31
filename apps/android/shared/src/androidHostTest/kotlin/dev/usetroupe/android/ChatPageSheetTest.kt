package dev.usetroupe.android

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.domain.PermissionCard
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.AgentId
import dev.usetroupe.android.core.model.PermissionOption
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.ToolKind
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.FakeWorkspaceApi
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.fakes.WorkFixtures
import dev.usetroupe.android.feature.chat.composer.ComposerEvent
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** A sheet opened from the composer or the transcript lies over the chat's header and the status bar too. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ChatPageSheetTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun app(ws: FakeWorkspace, chat: String) = AppRoutesScreenshotTest.App(
        FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
        FakeSessions(ws),
        LastPlace(hostId = Fixtures.HOST_A, chatId = chat),
    )

    private fun show(app: AppRoutesScreenshotTest.App, dark: Boolean = true) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
    }

    /** A chat whose agent asks for a command, as `d-always` in the mockup. */
    private fun asking(dark: Boolean = true): AppRoutesScreenshotTest.App {
        val ws = FakeWorkspace().apply { live("c1") }
        val card = PermissionCard(
            requestId = "req-1",
            sessionId = SessionId("c1"),
            agentId = AgentId("agent-1"),
            title = COMMAND,
            kind = ToolKind.Execute,
            toolCallId = "tool-1",
            options = listOf("allow_once" to "Allow once", "allow_always" to "Always allow", "reject_once" to "Reject")
                .map { (kind, name) -> PermissionOption(optionId = kind, name = name, kind = PermissionOptionKind(kind)) },
        )
        val model = ws.transcriptOf("c1").value
        ws.transcript("c1", model.copy(items = model.items + TranscriptItem.Permission(key = "perm:req-1", seq = 99, card = card)))
        return app(ws, "c1").also { show(it, dark) }
    }

    private fun AppRoutesScreenshotTest.App.askAlways() {
        vms.chat.onComposer(ComposerEvent.AskAlways("req-1", "allow_always", "Always allow", COMMAND))
        composeRule.waitForIdle()
        composeRule.onNodeWithText(ASK).assertIsDisplayed()
    }

    private fun capture(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/app_$name.png")

    @Test
    fun theWholeChatIsDimmedDark() {
        asking().askAlways()
        capture("d-always-dark")
    }

    @Test
    fun theWholeChatIsDimmedLight() {
        asking(dark = false).askAlways()
        capture("d-always-light")
    }

    @Test
    fun aTapOnTheHeaderClosesTheSheetAndNothingElse() {
        val app = asking()
        val menu = composeRule.onNodeWithContentDescription("Chat menu").fetchSemanticsNode().boundsInRoot.center
        app.askAlways()
        composeRule.onRoot().performTouchInput { click(Offset(menu.x, menu.y)) }
        composeRule.waitForIdle()
        composeRule.onNodeWithText(ASK).assertDoesNotExist()
        composeRule.onNodeWithText("Open terminal here").assertDoesNotExist()
        assertNull(app.vms.chat.composer.value.sheet)
    }

    /** The Work sheet stays open in the chat while a page slides over it: it is not over that page, and it is there on return. */
    @Test
    fun theWorkSheetStaysOnItsOwnPage() {
        val ws = FakeWorkspace(files = FakeWorkspaceApi(isRepo = false)).apply {
            live(WorkFixtures.CHAT)
            transcript(WorkFixtures.CHAT, WorkFixtures.transcript())
        }
        val app = app(ws, WorkFixtures.CHAT)
        show(app)
        val tab = hasText("Subagents", substring = true) and SemanticsMatcher.expectValue(SemanticsProperties.Role, Role.Tab)
        composeRule.onNodeWithTag("work-line").performClick()
        composeRule.waitForIdle()
        composeRule.onNode(tab).performClick()
        composeRule.waitForIdle()
        app.vms.chat.onWork(WorkEvent.OpenSubagent(WorkFixtures.DISPATCH, listOf(WorkFixtures.DISPATCH)))
        composeRule.waitForIdle()
        composeRule.onNode(tab).assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.waitForIdle()
        composeRule.onNode(tab).assertIsDisplayed()
    }

    private companion object {
        const val COMMAND = "rm -rf dist .turbo && bun run build"
        const val ASK = "Always allow this?"
    }
}
