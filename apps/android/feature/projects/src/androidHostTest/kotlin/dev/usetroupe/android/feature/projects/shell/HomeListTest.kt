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
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollToIndexAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.swipeRight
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

    private fun show(fontScale: Float = 1f, reducedMotion: Boolean? = null) = composeRule.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
            TroupeTheme(reducedMotion = reducedMotion) {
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
        composeRule.onNodeWithContentDescription("Clean up the build cache, Working, Claude Code, troupe-web, now").assertIsDisplayed()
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

    private val cache = HomeSamples.chats.first()
    private val second = HomeSamples.chat("second", "Update the lock file", "docs-site", RowStatus.NeedsYou, 60_000L)

    /** Focus with these two, which wait with a command each. */
    private fun twoAsk(chats: List<HomeChat> = listOf(cache, second), answers: Map<String, HomeAnswer> = emptyMap()): HomeUi {
        val details = mapOf(
            "cache" to HomeSamples.details.getValue("cache"),
            "second" to ChatDetail(ask = HomeSamples.command("second", "bun install")),
        ).filterKeys { id -> chats.any { it.id == id && it.status == RowStatus.NeedsYou } }
        return HomeSamples.home(HomeSamples.input(chats, details, answers).copy(view = HomeView.Focus))
    }

    /** The next card slides in for 350 ms, or stands there at once. */
    private fun aSecondTapIsNotForTheNextCard(reducedMotion: Boolean) {
        home = twoAsk()
        show(reducedMotion = reducedMotion)
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.mainClock.autoAdvance = false
        home = twoAsk(answers = mapOf("cache" to HomeAnswer.Settled(HomeSamples.details.getValue("cache").ask!!)))
        composeRule.waitForIdle()
        composeRule.mainClock.advanceTimeByFrame()
        if (reducedMotion) composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeBy(300)
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals("right after the first went", emptyList<Any>(), answers)

        composeRule.mainClock.advanceTimeBy(200)
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals(listOf(Triple("second", "r-second", true)), answers)
    }

    @Test
    fun aSecondTapIsNotForTheFocusCardThatSlidesIn() = aSecondTapIsNotForTheNextCard(reducedMotion = false)

    @Test
    fun aSecondTapIsNotForTheFocusCardThatStandsThereAtOnce() = aSecondTapIsNotForTheNextCard(reducedMotion = true)

    @Test
    fun aTapForTheLastFocusCardIsNotForTheOneBeforeIt() {
        home = twoAsk()
        show(reducedMotion = true)
        composeRule.onNodeWithText("rm -rf dist .turbo && bun run build").performTouchInput { swipeLeft(startX = right, endX = left) }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("bun install").assertIsDisplayed()
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.mainClock.autoAdvance = false
        // Its turn ended on the computer.
        home = twoAsk(listOf(cache, second.copy(status = RowStatus.Idle)))
        composeRule.waitForIdle()
        composeRule.mainClock.advanceTimeByFrame()
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals(emptyList<Any>(), answers)

        composeRule.mainClock.advanceTimeBy(400)
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals(listOf(Triple("cache", "r-cache", true)), answers)
    }

    @Test
    fun anotherChatThatStartsOrStopsWorkingDoesNotHoldBackTheButtons() {
        val flaky = HomeSamples.chats.single { it.id == "flaky" }
        home = twoAsk(listOf(cache))
        show(reducedMotion = true)
        composeRule.mainClock.advanceTimeBy(500)
        composeRule.mainClock.autoAdvance = false
        home = twoAsk(listOf(cache, flaky))
        composeRule.waitForIdle()
        composeRule.mainClock.advanceTimeByFrame()
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals("one starts", listOf(Triple("cache", "r-cache", true)), answers)

        home = twoAsk(listOf(cache))
        composeRule.waitForIdle()
        composeRule.mainClock.advanceTimeByFrame()
        composeRule.onNodeWithText("Reject").performClick()
        composeRule.mainClock.advanceTimeByFrame()
        assertEquals("one stops", Triple("cache", "r-cache", false), answers.last())
    }

    @Test
    fun theListUnderTheCardsStaysWhereItIsWhileTheyAreSwiped() {
        val high = HomeSamples.chat("high", "Rename the assets", "docs-site", RowStatus.NeedsYou, 120_000L)
        val details = mapOf(
            "cache" to HomeSamples.details.getValue("cache"),
            "second" to ChatDetail(ask = HomeSamples.command("second", "bun install")),
            "high" to ChatDetail(ask = HomeSamples.command("high", "cd docs && mv assets images")),
        )
        val failed = HomeAnswer.Failed(details.getValue("high").ask!!, "No reply came back. Your answer may not have arrived.")
        home = HomeSamples.home(HomeSamples.input(listOf(cache, second, high) + HomeSamples.resting, details, mapOf("high" to failed)).copy(view = HomeView.Focus))
        show()
        fun top() = composeRule.onNodeWithText("Today").getUnclippedBoundsInRoot().top
        val before = top()
        composeRule.onAllNodes(hasScrollToIndexAction())[1].performScrollToIndex(3)
        composeRule.onNodeWithText("Rename the assets").assertIsDisplayed()
        assertEquals(before, top())
    }

    @Test
    fun aViewComesBackWhereItWasLeft() {
        val chats = List(60) { HomeSamples.chat("c$it", "Chat ${it + 1}", "troupe-web", RowStatus.Idle, it * 60_000L) }
        fun seen(view: HomeView) = HomeSamples.home(HomeSamples.input(chats, emptyMap()).copy(view = view))
        home = seen(HomeView.Inbox)
        show()
        composeRule.onNode(hasScrollToIndexAction()).performScrollToIndex(55)
        composeRule.onNodeWithText("Chat 50").assertIsDisplayed()
        home = seen(HomeView.ByProject)
        composeRule.waitForIdle()
        composeRule.onAllNodesWithText("Chat 50").assertCountEquals(0)
        home = seen(HomeView.Inbox)
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Chat 50").assertIsDisplayed()
    }

    @Test
    fun aChatThatStartsToWaitShowsInFocusAlsoAfterASwipeAwayAndBack() {
        val working = HomeSamples.chats.filter { it.status == RowStatus.Working }
        home = HomeSamples.home(HomeSamples.input(working).copy(view = HomeView.Focus))
        show()
        composeRule.onNodeWithText("Running the test suite").performTouchInput { swipeLeft(startX = right, endX = left) }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Editing routes/upload.ts").assertIsDisplayed().performTouchInput { swipeRight(startX = left, endX = right) }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Running the test suite").assertIsDisplayed()

        home = HomeSamples.home(HomeSamples.input(listOf(cache) + working).copy(view = HomeView.Focus))
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
    }

    @Test
    fun aProjectThatTakesNoTaskHasNoPlusAndAnArchivedOneIsNotPicked() {
        val projects = HomeSamples.projects.map { it.copy(archived = it.id == "billing-api", hasPath = it.id != "docs-site") }
        home = HomeSamples.home(HomeSamples.byProject.copy(projects = projects))
        show()
        composeRule.onNodeWithContentDescription("New task in api-server").assertIsDisplayed()
        composeRule.onAllNodesWithContentDescription("New task in billing-api").assertCountEquals(0)
        composeRule.onAllNodesWithContentDescription("New task in docs-site").assertCountEquals(0)

        composeRule.onNodeWithText("billing-api").performClick()
        assertEquals(emptyList<ShellEvent>(), events)
        composeRule.onNodeWithText("docs-site").performClick()
        assertEquals(listOf<ShellEvent>(ShellEvent.SetFilter(ChatFilter.Project("docs-site"))), events)
    }

    @Test
    fun anotherComputersListStartsAtItsTop() {
        fun sixty(name: String) = HomeSamples.home(
            HomeSamples.input(List(60) { HomeSamples.chat("$name$it", "$name ${it + 1}", "troupe-web", RowStatus.Idle, it * 60_000L) }, emptyMap()),
        )
        var computer by mutableStateOf("Studio")
        home = sixty("Studio")
        composeRule.setContent {
            TroupeTheme {
                HomeScreen(ScopeUi("All chats", computer), home, {}, { _, _, _ -> }, composer = {}, accountInitials = "OC", tabBar = {})
            }
        }
        composeRule.onNode(hasScrollToIndexAction()).performScrollToIndex(55)
        composeRule.onNodeWithText("Studio 50").assertIsDisplayed()

        computer = "Laptop"
        home = sixty("Laptop")
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Laptop 1").assertIsDisplayed()
    }

    @Test
    fun twoComputersWithOneNameHaveTheirOwnPlace() {
        home = HomeSamples.home(HomeSamples.input(List(60) { HomeSamples.chat("c$it", "Chat ${it + 1}", "troupe-web", RowStatus.Idle, it * 60_000L) }, emptyMap()))
        var id by mutableStateOf("one")
        composeRule.setContent {
            TroupeTheme {
                HomeScreen(ScopeUi("All chats", "Studio"), home, {}, { _, _, _ -> }, composer = {}, accountInitials = "OC", tabBar = {}, computerId = id)
            }
        }
        composeRule.onNode(hasScrollToIndexAction()).performScrollToIndex(55)
        composeRule.onNodeWithText("Chat 50").assertIsDisplayed()
        id = "two"
        composeRule.onNodeWithText("Chat 1").assertIsDisplayed()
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
