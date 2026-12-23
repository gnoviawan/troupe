package dev.usetroupe.android.nav

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.mutableStateOf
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

/** The real NavDisplay under [NavMotion], stepped frame by frame. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w400dp-h800dp-mdpi")
class NavTransitionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val home = Route.TabRoot(Tab.Chats)
    private val chat = Route.Chat("c1")
    private val stack = mutableStateOf<List<Route>>(listOf(home))
    private val taps = mutableListOf<Route>()

    private fun show(reduced: Boolean = false) {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = reduced) {
                val motion = rememberNavMotion()
                NavDisplay(
                    backStack = stack.value,
                    entryDecorators = rememberScreenDecorators(),
                    transitionSpec = motion.change,
                    popTransitionSpec = motion.change,
                    predictivePopTransitionSpec = motion.swipeBack,
                    onBack = { stack.value = stack.value.dropLast(1) },
                    entryProvider = { route ->
                        routeEntry(route) { Box(Modifier.fillMaxSize().testTag(tag(it)).clickable { taps += it }) }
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
        composeRule.mainClock.advanceTimeByFrame()
        composeRule.mainClock.advanceTimeByFrame()
    }

    private fun x(route: Route) = position(route).x

    private fun y(route: Route) = position(route).y

    private fun position(route: Route): Offset = composeRule.onNodeWithTag(tag(route)).fetchSemanticsNode().positionInRoot

    private fun settle() {
        composeRule.mainClock.advanceTimeBy(1_000)
        composeRule.waitForIdle()
    }

    @Test
    fun aChatSlidesInFromTheRightOverHomeWhichShiftsAQuarter() {
        show()
        go(home, chat)
        assertTrue("starts off the right edge, was ${x(chat)}", x(chat) > 300f)
        composeRule.mainClock.advanceTimeBy(100)
        assertTrue("under way, was ${x(chat)}", x(chat) in 1f..200f)
        assertTrue("home moves the other way, was ${x(home)}", x(home) in -100f..-20f)
        assertEquals(0f, y(chat), 0f)
        composeRule.mainClock.advanceTimeBy(TroupeDurations.PAGE_IN.toLong())
        assertEquals(0f, x(chat), 0f)
        composeRule.onAllNodesWithTag(tag(home)).assertCountEquals(0)
    }

    @Test
    fun backSlidesTheChatOutTheWayItCame() {
        stack.value = listOf(home, chat)
        show()
        go(home)
        composeRule.mainClock.advanceTimeBy(80)
        assertTrue("leaves to the right, was ${x(chat)}", x(chat) > 100f)
        assertTrue("home comes back from the left, was ${x(home)}", x(home) in -80f..0f)
        composeRule.mainClock.advanceTimeBy(TroupeDurations.PAGE_OUT.toLong())
        assertEquals(0f, x(home), 0f)
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
    }

    @Test
    fun backDuringAPushTurnsRoundFromWhereThePageIs() {
        show()
        go(home, chat)
        composeRule.mainClock.advanceTimeBy(60)
        val turn = x(chat)
        go(home)
        assertTrue("no jump: $turn then ${x(chat)}", kotlin.math.abs(x(chat) - turn) < 60f)
        settle()
        assertEquals(0f, x(home), 0f)
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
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
        val launcher = Route.Launcher("p1")
        go(home, launcher)
        composeRule.mainClock.advanceTimeBy(60)
        assertTrue("from the bottom, was ${y(launcher)}", y(launcher) > 100f)
        assertEquals(0f, x(launcher), 0f)
        assertEquals("home stays where it is", 0f, x(home), 0f)
        settle()
        go(home, chat)
        assertEquals(Offset.Zero, position(chat))
        composeRule.onAllNodesWithTag(tag(launcher)).assertCountEquals(0)
    }

    @Test
    fun reducedMotionAndTabsShowTheNextScreenAtOnce() {
        show(reduced = true)
        go(home, chat)
        assertEquals(Offset.Zero, position(chat))
        go(Route.TabRoot(Tab.Files))
        assertEquals(Offset.Zero, position(Route.TabRoot(Tab.Files)))
        composeRule.onAllNodesWithTag(tag(chat)).assertCountEquals(0)
    }
}
