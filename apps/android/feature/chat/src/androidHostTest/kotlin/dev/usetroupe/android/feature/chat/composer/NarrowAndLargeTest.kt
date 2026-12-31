package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.connectors.ConnectorFakes
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.StandInChatHeader
import dev.usetroupe.android.feature.chat.transcript.TranscriptFakes
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.WorkFakes
import dev.usetroupe.android.feature.chat.work.WorkTab
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The chat, its composer and the composer's sheets where there is little room: nothing to tap runs off the side. */
abstract class LittleRoomTest(private val name: String, private val folder: String, private val fontScale: Float) {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun everythingToTapIsOnTheScreen() {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                TroupeTheme(dark = true, reducedMotion = true) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { scenes.getValue(name)() }
                }
            }
        }
        // The logos of the connectors are drawn off the main thread.
        repeat(3) {
            Thread.sleep(100)
            composeRule.waitForIdle()
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$folder/$name.png")
        val screen = composeRule.onRoot().getUnclippedBoundsInRoot()
        val inARowThatScrolls = hasAnyAncestor(SemanticsMatcher.keyIsDefined(SemanticsProperties.HorizontalScrollAxisRange))
        val buttons = composeRule.onAllNodes(hasClickAction() and inARowThatScrolls.not())
        val off = List(buttons.fetchSemanticsNodes().size) { buttons[it].getUnclippedBoundsInRoot() }
            .filter { it.left < screen.left || it.right > screen.right }
        assertEquals("off the side of $screen", emptyList<Any>(), off)
    }

    companion object {
        private fun chat(state: ComposerUiState, open: Boolean = false, work: WorkTab? = null): @Composable () -> Unit = {
            Column(Modifier.fillMaxSize()) {
                StandInChatHeader("Fix footer overlap on login", TranscriptFakes.LoginTestReply.agent, null)
                ChatWorkScreen(WorkFakes.chatWorking.state, onEvent = {}, modifier = Modifier.weight(1f), initialSheet = work) { dock ->
                    ChatTranscriptScreen(TranscriptFakes.LoginTestReply, onEvent = {}, composer = {
                        ChatComposer(state, onEvent = {}, opening = rememberComposerOpening(open = open), dock = dock)
                    })
                }
            }
            ComposerOverlays(state, onEvent = {})
        }

        private fun home(state: LauncherUiState): @Composable () -> Unit = { HomePage(state) }

        private fun add(assist: ComposerAssist) = chat(MenuFakes.attachSheet.copy(assist = assist))

        private val place = PickerFakes.newChat.copy(
            computerName = "Studio",
            projects = listOf(
                LauncherProject("p1", "troupe-web", branch = "main"),
                LauncherProject("p2", "billing-api", branch = "feat/invoices-for-every-customer"),
                LauncherProject("p3", "notes"),
            ),
            workspace = LauncherWorkspace(
                branch = "main",
                bases = listOf("main", "dev", "feat/login"),
                proposedBranch = "chat/1a2b3c4d",
                worktrees = listOf(LauncherWorktree("/w/login", "login-fix", "fix/login", usedBy = "Fix the flaky login test")),
            ),
        )

        private val scenes: Map<String, @Composable () -> Unit> = mapOf(
            "chat" to chat(PickerFakes.working),
            "composer-open" to chat(PickerFakes.idle.copy(draft = ComposerDraft("Fix the footer on every page")), open = true),
            "composer-steer" to chat(PickerFakes.working.copy(draft = ComposerDraft("Also the login page"), canSteer = true), open = true),
            "composer-files" to chat(MenuFakes.attachments, open = true),
            "request" to chat(ComposerFakes.approval),
            "request-always" to chat(ComposerFakes.approvalConfirm),
            "question" to chat(ComposerFakes.question),
            "question-typed" to chat(ComposerFakes.question.copy(draft = ComposerDraft("Keep both")), open = true),
            "form" to chat(ComposerFakes.elicitationForm),
            "queue" to chat(ComposerFakes.queued),
            "limit" to chat(ComposerFakes.limitReached),
            "limit-moving" to chat(ComposerFakes.limitMoving),
            "failed" to chat(ComposerFakes.turnFailed),
            "view-only" to chat(ComposerFakes.viewOnlyRequested),
            "mention-menu" to chat(MenuFakes.mentionChats, open = true),
            "slash-menu" to chat(MenuFakes.slashMenu, open = true),
            "sheet-model" to chat(PickerFakes.agentPicker, open = true),
            "sheet-model-limit" to chat(PickerFakes.agentPickerNearLimit, open = true),
            "sheet-mode" to chat(PickerFakes.agentPickerModes, open = true),
            "sheet-add" to add(ConnectorFakes.add),
            "sheet-mention" to add(MenuFakes.page(AddPage.Mention)),
            "sheet-mention-long" to add(MenuFakes.page(AddPage.Mention, of = MenuFakes.addLong)),
            "sheet-skills" to add(MenuFakes.page(AddPage.Skills)),
            "sheet-tools" to add(MenuFakes.page(AddPage.Tools)),
            "sheet-connectors" to add(ConnectorFakes.page(ConnectorFakes.state(ConnectorFakes.known))),
            "sheet-work" to chat(ComposerFakes.composerBusy, work = WorkTab.Changes),
            "sheet-languages" to {
                chat(PickerFakes.idle)()
                DictationLanguageSheetContent(StaticVoiceInput(VoicePhase.Idle, PickerFakes.dictationLanguages), visible = true, onDismiss = {}, initiallyAll = false)
            },
            "home" to home(place.copy(draft = ComposerDraft("Fix the footer"))),
            "sheet-project" to home(place.copy(sheet = LauncherSheet.Projects)),
            "sheet-branch" to home(place.copy(sheet = LauncherSheet.Workspace)),
        )

        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun names(): List<Array<Any>> = scenes.keys.map { arrayOf(it) }
    }
}

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w320dp-h640dp-xhdpi")
class NarrowTest(name: String) : LittleRoomTest(name, "narrow", 1f)

@RunWith(ParameterizedRobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w360dp-h740dp-xhdpi")
class LargeTextTest(name: String) : LittleRoomTest(name, "large-text", 1.5f)
