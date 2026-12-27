package dev.usetroupe.android.nav

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.navigation3.ui.NavDisplay
import androidx.navigationevent.DirectNavigationEventInput
import androidx.navigationevent.NavigationEvent
import androidx.navigationevent.compose.LocalNavigationEventDispatcherOwner
import dev.usetroupe.android.core.design.TroupeDurations
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.Tab
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val FRAME_MS = 16

/** The real NavDisplay under [NavMotion], stepped frame by frame. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w400dp-h800dp-mdpi")
class NavTransitionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val home = Route.TabRoot(Tab.Chats)
    private val chat = ChatsRoute.Chat("c1")
    private val stack = mutableStateOf<List<Route>>(listOf(home))
    private val taps = mutableListOf<Route>()
    private val swipe = DirectNavigationEventInput()

    /** How often each page was built from nothing, by the route it opened with. */
    private val opened = mutableListOf<Route>()

    private fun show(reduced: Boolean = false) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = reduced) {
                val motion = rememberNavMotion()
                val back = LocalNavigationEventDispatcherOwner.current!!.navigationEventDispatcher
                DisposableEffect(back) {
                    back.addInput(swipe)
                    onDispose { back.removeInput(swipe) }
                }
                NavDisplay(
                    backStack = stack.value,
                    entryDecorators = rememberScreenDecorators(),
                    transitionSpec = motion.change,
                    popTransitionSpec = motion.change,
                    predictivePopTransitionSpec = motion.swipeBack,
                    onBack = {
                        motion.onBack()
                        stack.value = stack.value.dropLast(1)
                    },
                    entryProvider = { route ->
                        routeEntry(route) {
                            LaunchedEffect(Unit) { opened += it }
                            Box(Modifier.fillMaxSize().testTag(tag(it)).clickable { taps += it })
                        }
                    },
                )
            }
        }
        composeRule.waitForIdle()
        composeRule.mainClock.autoAdvance = false
    }

    private fun tag(route: Route) = Route.encode(route)

    private fun go(vararg routes: Route) {
        stack.value = routes.toList()
        play(2 * FRAME_MS)
    }

    /** Steps frames. With the clock stopped, state written since the last one is only seen once it is applied. */
    private fun play(ms: Int) {
        repeat(ms / FRAME_MS) {
            composeRule.runOnUiThread { Snapshot.sendApplyNotifications() }
            composeRule.waitForIdle()
            composeRule.mainClock.advanceTimeByFrame()
        }
        composeRule.waitForIdle()
    }

    private fun x(route: Route) = position(route).x

    private fun y(route: Route) = position(route).y

    private fun position(route: Route): Offset = composeRule.onNodeWithTag(tag(route)).fetchSemanticsNode().positionInRoot

    private fun settle() {
        play(600)
    }

    @Test
    fun aChatSlidesInFromTheRightOverHomeWhichShiftsAQuarter() {
        show()
        go(home, chat)
        assertTrue("starts off the right edge, was ${x(chat)}", x(chat) > 300f)
        play(100)
        assertTrue("under way, was ${x(chat)}", x(chat) in 1f..200f)
        assertTrue("home moves the other way, was ${x(home)}", x(home) in -100f..-20f)
        assertEquals(0f, y(chat), 0f)
        play(TroupeDurations.PAGE_IN + 3 * FRAME_MS)
        assertEquals(0f, x(chat), 0f)
        composeRule.onAllNodesWithTag(tag(home)).assertCountEquals(0)
    }

    @Test
    fun backSlidesTheChatOutTheWayItCame() {
        stack.value = listOf(home, chat)
        show()
        go(home)
        play(80)
        assertTrue("leaves to the right, was ${x(chat)}", x(chat) > 100f)
        assertTrue("home comes back from the left, was ${x(home)}", x(home) in -80f..0f)
        play(TroupeDurations.PAGE_OUT + 3 * FRAME_MS)
        assertEquals(0f, x(home), 0f)
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
    }

    @Test
    fun backDuringAPushTurnsRoundFromWhereThePageIs() {
        show()
        go(home, chat)
        play(60)
        val turn = x(chat)
        go(home)
        assertTrue("no jump: $turn then ${x(chat)}", kotlin.math.abs(x(chat) - turn) < 100f)
        settle()
        assertEquals(0f, x(home), 0f)
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
    }

    private fun swipeTo(progress: Float) {
        composeRule.runOnUiThread { swipe.backStarted(NavigationEvent(NavigationEvent.EDGE_LEFT)) }
        play(2 * FRAME_MS)
        for (step in 1..5) {
            composeRule.runOnUiThread { swipe.backProgressed(NavigationEvent(NavigationEvent.EDGE_LEFT, progress * step / 5)) }
            play(2 * FRAME_MS)
        }
    }

    /** Where the chat is on each frame until it is gone or [ms] pass. */
    private fun chatPath(ms: Int): List<Float> = buildList {
        repeat(ms / FRAME_MS) {
            play(FRAME_MS)
            val node = composeRule.onAllNodesWithTag(tag(chat)).fetchSemanticsNodes().firstOrNull() ?: return@buildList
            add(node.positionInRoot.x)
        }
    }

    @Test
    fun aSwipeCarriesTheChatWithTheFingerAndEndsFromWhereItWasLetGo() {
        stack.value = listOf(home, chat)
        show()
        swipeTo(0.4f)
        assertEquals("under the finger", 160f, x(chat), 2f)
        assertEquals(-60f, x(home), 2f)
        composeRule.runOnUiThread { swipe.backCompleted() }
        val path = chatPath(TroupeDurations.PAGE_OUT + 4 * FRAME_MS)
        val steps = (listOf(160f) + path).zipWithNext { a, b -> b - a }
        assertTrue("only ever moves on, in small steps: $path", steps.all { it in -1f..110f })
        assertTrue("slides out, does not cut: $path", path.count { it in 165f..395f } >= 3)
        settle()
        assertEquals(0f, x(home), 0f)
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
    }

    @Test
    fun aCancelledSwipePutsTheChatBack() {
        stack.value = listOf(home, chat)
        show()
        swipeTo(0.4f)
        composeRule.runOnUiThread { swipe.backCancelled() }
        val path = chatPath(TroupeDurations.PAGE_OUT)
        val steps = (listOf(160f) + path).zipWithNext { a, b -> b - a }
        assertTrue("only ever moves back, in small steps: $path", steps.all { it in -110f..1f })
        settle()
        assertEquals(0f, x(chat), 0f)
        composeRule.onAllNodesWithTag(tag(home)).assertCountEquals(0)
    }

    @Test
    fun aCoveredScreenTakesNoSecondTap() {
        show()
        go(home, chat)
        composeRule.onRoot().performTouchInput {
            down(Offset(5f, 400f))
            up()
        }
        settle()
        assertEquals(emptyList<Route>(), taps)
        composeRule.onRoot().performTouchInput {
            down(Offset(5f, 400f))
            up()
        }
        settle()
        assertEquals(listOf<Route>(chat), taps)
    }

    @Test
    fun newChatRisesOverHomeAndTurnsIntoItsChatWithoutMoving() {
        show()
        val launcher = ChatsRoute.Launcher("p1")
        go(home, launcher)
        play(60)
        assertTrue("from the bottom, was ${y(launcher)}", y(launcher) > 100f)
        assertEquals(0f, x(launcher), 0f)
        assertEquals("home stays where it is", 0f, x(home), 0f)
        settle()
        go(home, chat)
        assertEquals(Offset.Zero, position(chat))
        play(3 * FRAME_MS)
        composeRule.onAllNodesWithTag(tag(launcher)).assertCountEquals(0)
    }

    @Test
    fun aStartingChatBecomesItsChatInTheSamePage() {
        show()
        val starting = ChatsRoute.Starting("new:t1", from = null)
        val started = ChatsRoute.Chat("c1", screen = "new:t1")
        go(home, starting)
        play(60)
        val x = x(starting)
        assertTrue("slides in like a chat, was $x", x > 0f)
        go(home, started)
        assertTrue("and goes on from there: $x then ${x(started)}", x(started) in 0f..x)
        settle()
        assertEquals(Offset.Zero, position(started))
        composeRule.onAllNodesWithTag(tag(starting)).assertCountEquals(0)
        val switched = ChatsRoute.Chat("c2", screen = "new:t1")
        go(home, switched)
        assertEquals("a page at rest stays at rest", Offset.Zero, position(switched))
        assertEquals("one page all the way", listOf(home, starting), opened)
    }

    @Test
    fun reducedMotionAndTabsShowTheNextScreenAtOnce() {
        show(reduced = true)
        go(home, chat)
        assertEquals(Offset.Zero, position(chat))
        go(Route.TabRoot(Tab.Files))
        assertEquals(Offset.Zero, position(Route.TabRoot(Tab.Files)))
        play(3 * FRAME_MS)
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
    }
}
