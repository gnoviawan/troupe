package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.StandInChatHeader
import dev.usetroupe.android.feature.chat.transcript.TranscriptFakes
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import dev.usetroupe.android.feature.chat.work.WorkFakes
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The cards over the input when what they hold is long, named after the version 3 screens (`d-long`, `d-review`, ...), at 412x915dp. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class LongDecisionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var composer by mutableStateOf(ComposerFakes.approval)
    private val events = mutableListOf<ComposerEvent>()

    private fun show(state: ComposerUiState, dark: Boolean = true, work: ChatWorkUiState = ChatWorkUiState()) {
        composer = state
        val onEvent: (ComposerEvent) -> Unit = {
            events += it
            composer = composer.reduce(it)
        }
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg)) {
                    Column(Modifier.fillMaxSize()) {
                        StandInChatHeader("Check every link on the landing page", TranscriptFakes.LoginTestReply.agent, "Needs you", warning = true)
                        ChatWorkScreen(work, onEvent = {}, modifier = Modifier.weight(1f)) { strip ->
                            ChatTranscriptScreen(TranscriptFakes.LoginTestReply, onEvent = {}, composer = { ChatComposer(composer, onEvent, dock = strip) })
                        }
                    }
                    ComposerOverlays(composer, onEvent)
                }
            }
        }
    }

    private fun capture(name: String, dark: Boolean) =
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/long-decision/${name}_${if (dark) "dark" else "light"}.png")

    private fun command(words: String) = ComposerFakes.approval.copy(permission = ComposerFakes.approval.permission!!.copy(toolTitle = words))

    private fun long(dark: Boolean) {
        show(command(LONG), dark)
        capture("d-long", dark)
    }

    @Test fun longDark() = long(dark = true)

    @Test fun longLight() = long(dark = false)

    private fun review(dark: Boolean) {
        show(command(LONG), dark)
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composeRule.waitForIdle()
        capture("d-review", dark)
    }

    @Test fun reviewDark() = review(dark = true)

    @Test fun reviewLight() = review(dark = false)

    @Test
    fun shortDark() {
        show(command("rm -rf dist .turbo"))
        capture("d-short", dark = true)
    }

    @Test
    fun alwaysDark() {
        show(command(LONG).reduce(ComposerEvent.AskAlways("perm-approval", "allow-always", "Always allow", LONG)))
        composeRule.onAllNodesWithText("Always allow").onLast().assertIsDisplayed()
        composeRule.onNodeWithText("Cancel").assertIsDisplayed()
        capture("d-always", dark = true)
    }

    @Test
    fun questionDark() {
        show(ComposerFakes.question)
        capture("d-question", dark = true)
    }

    @Test
    fun formDark() {
        show(ComposerFakes.elicitationForm)
        capture("d-form", dark = true)
    }

    @Test
    fun planDark() {
        show(ComposerFakes.working, work = WorkFakes.chatWorking.state)
        capture("d-plan", dark = true)
    }

    @Test
    fun theWholeCommandOpensOverTheSameButtonsAndOneOfThemAnswers() {
        show(command(LONG))
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composeRule.onNodeWithTag("command-lines").assertIsDisplayed()
        val inSheet = composeRule.onAllNodesWithText("Allow once").onLast()
        inSheet.performClick()
        assertEquals("a tap right after the sheet opens is a double tap", listOf<ComposerEvent>(ComposerEvent.ShowCommand("perm-approval")), events)
        SystemClock.sleep(500)
        inSheet.performClick()
        assertEquals(ComposerEvent.RespondPermission("perm-approval", "allow-once"), events.last())
        composeRule.onNodeWithTag("command-lines").assertDoesNotExist()
    }

    @Test
    fun theSheetLeavesWithItsRequest() {
        show(command(LONG))
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composer = composer.copy(permission = ComposerFakes.approval.permission!!.copy(requestId = "next", toolTitle = LONG))
        composeRule.onNodeWithTag("command-lines").assertDoesNotExist()
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
    }

    @Test
    fun aCommandThatFitsHasNoShowAll() {
        show(command(List(6) { "echo ${it + 1}" }.joinToString("\n")))
        composeRule.onNodeWithTag("decision-command").assertIsDisplayed()
        composeRule.onNode(hasText("Show", substring = true) and hasAnyAncestor(hasTestTag("decision-card"))).assertIsNotDisplayed()
    }

    @Test
    fun oneEndlessLineSaysShowItAll() {
        show(command("x".repeat(5_000)))
        composeRule.onNodeWithText("Show it all").assertIsDisplayed()
    }

    private companion object {
        val LONG = """
        cd ~/code/troupe-web/apps/landing && python3 - <<'PY'
        import json, re
        from pathlib import Path

        root = Path("content/pages")
        seen, broken = {}, []

        for page in sorted(root.glob("**/*.mdx")):
            text = page.read_text()
            front = re.match(r"---\n(.*?)\n---", text, re.S)
            if not front:
                broken.append((page, "no front matter"))
                continue
            meta = dict(
                line.split(":", 1)
                for line in front.group(1).splitlines()
                if ":" in line
            )
            slug = meta.get("slug", page.stem).strip()
            if slug in seen:
                broken.append((page, f"same slug as {seen[slug]}"))
            seen[slug] = page
            for link in re.findall(r"\]\((/[^)#]+)", text):
                if not (root / f"{link.strip('/')}.mdx").exists():
                    broken.append((page, f"dead link {link}"))

        for page, why in broken:
            print(f"{page}: {why}")

        Path("dist/links.json").write_text(
            json.dumps({k: str(v) for k, v in seen.items()}, indent=2)
        )
        if broken:
            raise SystemExit(f"{len(broken)} problems")
        print("all links are good")
        PY
        bun run build && bun run test:links
        """.trimIndent()
    }
}
