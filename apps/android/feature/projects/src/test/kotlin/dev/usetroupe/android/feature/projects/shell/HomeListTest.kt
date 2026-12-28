package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ChatDetail
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a tap on Home does, and what the list keeps in place. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xhdpi")
class HomeListTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var home by mutableStateOf(HomeSamples.home())
    private val events = mutableListOf<ShellEvent>()
    private val answers = mutableListOf<Triple<String, String, Boolean>>()

    private fun show(fontScale: Float = 1f) = composeRule.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
            TroupeTheme {
                Box(Modifier.fillMaxSize()) {
                    HomeBodyPane(home.body, canArchive = true, onEvent = { events += it }, onAnswer = { chat, request, allow -> answers += Triple(chat, request, allow) })
                }
            }
        }
    }

    @Test
    fun aTapThatWasMeantForTheListDoesNotAnswer() {
        composeRule.mainClock.autoAdvance = false
        show()
        composeRule.mainClock.advanceTimeBy(300)
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertTrue(answers.isEmpty())

        composeRule.mainClock.advanceTimeBy(200)
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals(listOf(Triple("cache", "r-cache", true)), answers)
    }

    @Test
    fun rejectAnswersAndReviewOpensTheChat() {
        show()
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.onNodeWithText("Reject").performClick()
        assertEquals(listOf(Triple("cache", "r-cache", false)), answers)

        home = HomeSamples.home(HomeSamples.input(HomeSamples.withScript))
        composeRule.waitForIdle()
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.onNodeWithText("Review 37 lines").performClick()
        assertEquals(listOf<ShellEvent>(ShellEvent.SelectChat("links")), events)
        assertEquals(1, answers.size)
    }

    @Test
    fun theAnswerIsReadBeforeTheChatMovesOn() {
        show()
        val ask = HomeSamples.details.getValue("cache").ask!!
        home = HomeSamples.home(HomeSamples.input(answers = mapOf("cache" to HomeAnswer.Told(ask, Said("Allowed once", Said.Icon.Allowed)))))
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Allowed once").assertIsDisplayed()
        composeRule.onAllNodesWithText("Reject").assertCountEquals(0)
        composeRule.onNodeWithText("rm -rf dist .turbo && bun run build").assertIsDisplayed()

        home = HomeSamples.home(HomeSamples.input(answers = mapOf("cache" to HomeAnswer.Settled(ask))))
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Clean up the build cache, Working, troupe-web, now").assertIsDisplayed()
        composeRule.onNodeWithText("Which footer should I keep?").assertIsDisplayed()
        composeRule.onNodeWithText("Answer").assertIsDisplayed()
        composeRule.onAllNodesWithText("rm -rf dist .turbo && bun run build").assertCountEquals(0)
    }

    @Test
    fun aChatThatBeginsToWaitComesInOverTheListYouAreLookingAt() {
        home = HomeSamples.home(HomeSamples.input(HomeSamples.resting))
        show()
        composeRule.onNodeWithText("Today").assertIsDisplayed()
        home = HomeSamples.home()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Needs you").assertIsDisplayed()
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
    }

    @Test
    fun fiveWaitingChatsShowAndTheRestIsOneTapAway() {
        val waiting = List(12) { HomeSamples.chat("w$it", "Task ${it + 1}", "troupe-web", RowStatus.NeedsYou, it * 60_000L) }
        home = HomeSamples.home(HomeSamples.input(waiting, emptyMap()))
        show()
        composeRule.onNodeWithText("Task 5").assertIsDisplayed()
        composeRule.onAllNodesWithText("Task 6").assertCountEquals(0)
        composeRule.onNodeWithText("7 more").performClick()
        composeRule.onNodeWithText("Task 6").assertIsDisplayed()
        composeRule.onAllNodesWithText("7 more").assertCountEquals(0)
    }

    @Test
    fun fiveHundredChatsScrollToTheLast() {
        val many = List(500) { HomeSamples.chat("m$it", "Chat ${it + 1}", "troupe-web", RowStatus.Idle, it * 3_600_000L) }
        home = HomeSamples.home(HomeSamples.input(many, emptyMap()))
        show()
        composeRule.onNode(hasScrollToIndexAction()).performScrollToNode(SemanticsMatcher("the last chat") { node ->
            node.config.any { (key, value) -> key.name == "ContentDescription" && value.toString().startsWith("[Chat 500,") }
        })
        composeRule.onNodeWithText("Chat 500").assertIsDisplayed()
    }

    @Test
    fun theButtonsStayOnThePageAtTwiceTheTextSize() {
        show(fontScale = 2f)
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
        composeRule.onNodeWithText("Reject").assertIsDisplayed()
    }

    @Test
    fun aProjectOpensItsOtherChatsAndTakesANewTask() {
        home = HomeSamples.home(HomeSamples.byProject)
        show()
        composeRule.onNodeWithText("+214 \u221238").assertIsDisplayed()
        composeRule.onAllNodesWithText("Search is slow on big folders").assertCountEquals(0)
        composeRule.onNodeWithText("1 more").performClick()
        composeRule.onNodeWithText("Search is slow on big folders").assertIsDisplayed()

        composeRule.onNodeWithContentDescription("New task in api-server").performClick()
        composeRule.onNodeWithText("api-server").performClick()
        composeRule.onNodeWithText("Fix the flaky login test").performClick()
        assertEquals(
            listOf(ShellEvent.NewTask("api-server"), ShellEvent.SetFilter(ChatFilter.Project("api-server")), ShellEvent.SelectChat("flaky")),
            events,
        )
    }

    @Test
    fun eachFocusCardAnswersItsOwnChat() {
        val second = HomeSamples.chat("second", "Update the lock file", "docs-site", RowStatus.NeedsYou, 60_000L)
        val input = HomeSamples.input(HomeSamples.chats + second, HomeSamples.details + ("second" to ChatDetail(ask = HomeSamples.command("second", "bun install"))))
        home = HomeSamples.home(input.copy(view = HomeView.Focus))
        show()
        // A quick swipe over the whole width goes on past the second card, wherever on the card it starts.
        composeRule.onNodeWithText("Clean up the build cache").assertIsDisplayed()
            .performTouchInput { swipeLeft(startX = right - 40.dp.toPx(), endX = right - 290.dp.toPx(), durationMillis = 300) }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("bun install").assertIsDisplayed()
        composeRule.mainClock.advanceTimeBy(500)
        // The first card stays laid out beside the page.
        composeRule.onAllNodesWithText("Reject")[1].assertIsDisplayed().performClick()
        assertEquals(listOf(Triple("second", "r-second", false)), answers)
    }

    @Test
    fun theNextCardComesInWhenTheFirstOneIsAnswered() {
        home = HomeSamples.home(HomeSamples.input().copy(view = HomeView.Focus))
        show()
        val ask = HomeSamples.details.getValue("cache").ask!!
        home = HomeSamples.home(HomeSamples.input(answers = mapOf("cache" to HomeAnswer.Settled(ask))).copy(view = HomeView.Focus))
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Which footer should I keep?").assertIsDisplayed()
        composeRule.onAllNodesWithText("rm -rf dist .turbo && bun run build").assertCountEquals(0)
    }

    @Test
    fun aStarterAndTryAgainSayWhatWasTapped() {
        home = HomeSamples.home(HomeSamples.input(emptyList()))
        show()
        composeRule.onNodeWithText("Find and fix a bug").performClick()
        home = HomeUi(HomeBody.Away("Studio"))
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(listOf(ShellEvent.StartFromStarter("Find and fix a bug"), ShellEvent.TryAgain), events)
    }
}
