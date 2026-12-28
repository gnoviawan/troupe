package dev.usetroupe.android.core.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotFocused
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performMouseInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.requestFocus
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

private const val FRAME_MS = 16

@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w400dp-h800dp-mdpi")
class SheetMotionTest {
    @get:Rule
    val composeRule = createComposeRule()

    // A closing overlay has no semantics, so the body is followed by its layout.
    private var body: LayoutCoordinates? = null

    @Composable
    private fun Body() = Box(Modifier.fillMaxWidth().height(300.dp).onGloballyPositioned { body = it })

    private fun bodyTop() = composeRule.runOnUiThread { body!!.positionInRoot().y }

    private fun assertBodyGone() = assertFalse(body!!.isAttached)

    /** Steps [count] frames. With the clock stopped, state written since the last one is only seen once it is applied. */
    private fun frames(count: Int) {
        repeat(count) {
            composeRule.runOnUiThread { Snapshot.sendApplyNotifications() }
            composeRule.waitForIdle()
            composeRule.mainClock.advanceTimeByFrame()
        }
        composeRule.waitForIdle()
    }

    @Test
    fun aSheetDismissedWhileItOpensTurnsRoundWithoutAJump() {
        val open = mutableStateOf(false)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    TroupeMobileSheet(visible = open.value, onDismissRequest = {}, title = "Sheet") {
                        Body()
                    }
                }
            }
        }
        composeRule.mainClock.autoAdvance = false
        open.value = true
        frames(6)
        val rising = bodyTop()
        assertTrue("half way, was $rising", rising > 500f)

        open.value = false
        frames(2)
        assertTrue("$rising then ${bodyTop()}", kotlin.math.abs(bodyTop() - rising) < 80f)
        frames(TroupeDurations.SHEET_CLOSE / FRAME_MS + 6)
        assertBodyGone()
    }

    @Test
    fun aHostedSheetPlaysItsCloseAfterItsStateIsGone() {
        val state = mutableStateOf<String?>("Rename")
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    SheetHost(state.value) { title ->
                        TroupeMobileSheet(visible = true, onDismissRequest = {}, title = title) {
                            Body()
                            TroupePhoneModal(visible = false, onDismissRequest = {}, title = "", confirmLabel = "", onConfirm = {})
                        }
                    }
                }
            }
        }
        composeRule.waitForIdle()
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        state.value = null
        frames(4)
        assertTrue("on its way down from $open, was ${bodyTop()}", bodyTop() > open)
        frames(TroupeDurations.SHEET_CLOSE / FRAME_MS + 6)
        assertBodyGone()

        composeRule.mainClock.autoAdvance = true
        state.value = "Again"
        composeRule.waitForIdle()
        assertEquals(open, bodyTop(), 1f)
    }

    @Test
    fun aCancelledConfirmCannotBePressedOnItsWayOut() {
        val open = mutableStateOf(true)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                TroupePhoneModal(
                    visible = open.value,
                    onDismissRequest = {},
                    title = "Delete?",
                    confirmLabel = "Delete",
                    onConfirm = {},
                    body = { Body() },
                )
            }
        }
        composeRule.onNodeWithText("Delete").assertExists()
        composeRule.mainClock.autoAdvance = false
        open.value = false
        frames(3)
        assertTrue("still fading out", body!!.isAttached)
        composeRule.onNodeWithText("Delete").assertDoesNotExist()
        frames(TroupeDurations.DIALOG_OUT / FRAME_MS + 6)
        assertBodyGone()
    }

    @Test
    fun aQuestionTakesNoAnswerUntilItIsAllThere() {
        val open = mutableStateOf(false)
        var answers = 0
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                TroupePhoneModal(visible = open.value, onDismissRequest = { answers++ }, title = "Approve?", confirmLabel = "Approve", onConfirm = { answers++ })
            }
        }
        composeRule.waitForIdle()
        composeRule.mainClock.autoAdvance = false
        open.value = true
        frames(4)
        composeRule.onNodeWithText("Approve").performTouchInput { click() }
        frames(2)
        assertEquals("the second tap of a double tap", 0, answers)
        frames(TroupeDurations.DIALOG_IN / FRAME_MS + 6)
        composeRule.onNodeWithText("Approve").performTouchInput { click() }
        frames(2)
        assertEquals(1, answers)
    }

    @Test
    fun openingTakesFocusFromTheScreenAndAFieldInTheSheetKeepsIt() {
        val open = mutableStateOf(false)
        val withField = mutableStateOf(false)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize()) {
                    // Out of touch mode the window hands dropped focus to its first focusable, which must not be the composer.
                    Box(Modifier.size(10.dp).focusable())
                    BasicTextField("", {}, Modifier.testTag("composer"))
                    TroupeMobileSheet(visible = open.value, onDismissRequest = {}, title = "Sheet") {
                        if (withField.value) {
                            val focus = remember { FocusRequester() }
                            LaunchedEffect(Unit) { focus.requestFocus() }
                            BasicTextField("", {}, Modifier.focusRequester(focus).testTag("field"))
                        }
                    }
                }
            }
        }
        composeRule.onNodeWithTag("composer").requestFocus()
        open.value = true
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("composer").assertIsNotFocused()

        open.value = false
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("composer").requestFocus()
        withField.value = true
        open.value = true
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("field").assertIsFocused()
    }

    @Test
    fun aSheetLeftOpenIsAlreadyUpWhenItsScreenReturns() {
        val restoration = StateRestorationTester(composeRule)
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                Box(Modifier.fillMaxSize()) {
                    TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Work") {
                        Body()
                    }
                }
            }
        }
        composeRule.waitForIdle()
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        restoration.emulateSavedInstanceStateRestore()
        frames(1)
        assertEquals(open, bodyTop(), 1f)
    }

    private val open = mutableStateOf(true)
    private val path = mutableStateOf(emptyList<String>())
    private val views = mutableMapOf<String?, LayoutCoordinates>()

    private var taps = 0

    /** Two views, of [root] and 200dp, that count their taps; a drag closes the sheet unless [keeps]. */
    private fun sheetWithTwoViews(reduced: Boolean = false, keeps: Boolean = false, root: Dp = 300.dp) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = reduced) {
            Box(Modifier.fillMaxSize().testTag("screen")) {
                TroupeMobileSheet(
                    visible = open.value,
                    onDismissRequest = { if (!keeps) open.value = false },
                    title = "Sheet",
                    path = path.value,
                    bodyPadding = PaddingValues(0.dp),
                ) { route ->
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .height(if (route == null) root else 200.dp)
                            .testTag(route ?: "root")
                            .onGloballyPositioned { views[route] = it }
                            .clickable { taps++ },
                    )
                }
            }
        }
    }

    private fun place(route: String?) = composeRule.runOnUiThread { views[route]?.takeIf { it.isAttached }?.positionInRoot() }

    @Test
    fun aPageInASheetTurnsRoundHalfWayAndTheSheetFollowsItsHeight() {
        sheetWithTwoViews()
        composeRule.waitForIdle()
        val rest = place(null)!!
        composeRule.mainClock.autoAdvance = false
        path.value = listOf("model")
        frames(7)
        val pushed = place("model")!!
        assertTrue("on its way in, was $pushed", pushed.x in 5f..395f)
        assertTrue("the old one goes left, was ${place(null)}", place(null)!!.x < -5f)

        path.value = emptyList()
        frames(2)
        assertTrue("$pushed then ${place("model")}", kotlin.math.abs(place("model")!!.x - pushed.x) < 60f)
        // A move that is turned round goes back on a spring, so give it longer than the plain 200ms.
        frames(60)
        assertEquals(rest, place(null))
        assertEquals(null, place("model"))

        path.value = listOf("model")
        frames(TroupeDurations.SHEET_OPEN / FRAME_MS + 8)
        // 100dp less, so the page starts 100dp lower.
        assertEquals(rest.y + 100f, place("model")!!.y, 1f)
        assertEquals(0f, place("model")!!.x, 0f)
    }

    @Test
    fun theSheetFollowsTheFingerAndComesBackWhenItWasNotFar() {
        sheetWithTwoViews(reduced = true)
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.onNodeWithText("Sheet").performTouchInput {
            down(center)
            repeat(4) { moveBy(Offset(0f, 10f)) }
        }
        composeRule.waitForIdle()
        assertEquals("also without animations", rest + 40f, place(null)!!.y, 1f)
        composeRule.onNodeWithText("Sheet").performTouchInput {
            advanceEventTime(300)
            up()
        }
        composeRule.waitForIdle()
        assertEquals(rest, place(null)!!.y, 0f)
        assertTrue(open.value)
    }

    @Test
    fun aBodyAtItsTopPullsTheSheetDownAndAFlickClosesIt() {
        sheetWithTwoViews()
        composeRule.onNodeWithTag("root").performTouchInput { swipeDown(startY = 20f, endY = 200f, durationMillis = 120) }
        composeRule.waitForIdle()
        assertFalse(open.value)
        assertEquals(null, place(null))
    }

    @Test
    fun theButtonsOfASheetStayOnTheScreenUnderALongBody() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.fillMaxSize().testTag("screen")) {
                    TroupeMobileSheet(
                        visible = true,
                        onDismissRequest = {},
                        title = "Run this command?",
                        footer = { Box(Modifier.fillMaxWidth().height(100.dp).testTag("buttons")) },
                    ) { Box(Modifier.fillMaxWidth().height(3000.dp).testTag("body")) }
                }
            }
        }
        val buttons = composeRule.onNodeWithTag("buttons").getUnclippedBoundsInRoot()
        assertTrue(buttons.bottom <= composeRule.onNodeWithTag("screen").getUnclippedBoundsInRoot().bottom)
        composeRule.onNodeWithTag("body").performTouchInput { swipeUp(startY = 300f, endY = 50f) }
        composeRule.waitForIdle()
        assertEquals(buttons, composeRule.onNodeWithTag("buttons").getUnclippedBoundsInRoot())
    }

    @Test
    fun aSheetItsOwnerKeepsComesBackAfterAPull() {
        sheetWithTwoViews(keeps = true)
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.onNodeWithTag("root").performTouchInput { swipeDown(startY = 20f, endY = 200f, durationMillis = 120) }
        composeRule.mainClock.advanceTimeBy(1_500)
        composeRule.waitForIdle()
        assertEquals(rest, place(null)!!.y, 0.5f)
    }

    /** Pulls the sheet down by its title. From 100dp letting go closes it. */
    private fun pullByTheTitle(by: Float = 100f, end: TouchInjectionScope.() -> Unit) = composeRule.onNodeWithText("Sheet").performTouchInput {
        down(center)
        repeat(10) { moveBy(Offset(0f, by / 10f)) }
        end()
    }

    @Test
    fun aSheetCaughtOnItsWayOutAndPulledBackUpIsOpenAndWorks() {
        sheetWithTwoViews()
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.mainClock.autoAdvance = false
        pullByTheTitle {
            advanceEventTime(300)
            up()
        }
        frames(4)
        val leaving = place(null)!!.y
        assertTrue("on its way out, was $leaving, rest $rest", leaving > rest + 100f && leaving < 800f)

        // By place, not by its words: a closing sheet has no semantics.
        composeRule.onNodeWithTag("screen").performTouchInput {
            down(Offset(200f, leaving - 30f))
            repeat(10) { moveBy(Offset(0f, (rest - leaving) / 10f)) }
            advanceEventTime(300)
            up()
        }
        frames(60)
        assertEquals(rest, place(null)!!.y, 0.5f)
        assertTrue("its owner still shows it", open.value)
        composeRule.onNodeWithTag("screen").performTouchInput { click(Offset(200f, rest + 100f)) }
        frames(2)
        assertEquals(1, taps)
    }

    @Test
    fun aPullPastThePointClosesTheSheetAlsoWithoutAnimations() {
        sheetWithTwoViews(reduced = true)
        pullByTheTitle {
            advanceEventTime(300)
            up()
        }
        composeRule.waitForIdle()
        assertFalse(open.value)
        assertEquals(null, place(null))
    }

    @Test
    fun aPullTheSystemTakesAwayKeepsTheSheet() {
        sheetWithTwoViews()
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        pullByTheTitle { cancel() }
        composeRule.waitForIdle()
        assertTrue("by its title", open.value)
        assertEquals(rest, place(null)!!.y, 0.5f)

        composeRule.onNodeWithTag("root").performTouchInput {
            down(Offset(200f, 20f))
            repeat(15) { moveBy(Offset(0f, 10f)) }
            cancel()
        }
        composeRule.waitForIdle()
        assertTrue("by its body", open.value)
        assertEquals(rest, place(null)!!.y, 0.5f)
    }

    @Test
    fun aQuickScrollBackToTheTopOfALongSheetKeepsIt() {
        sheetWithTwoViews(root = 3_000.dp)
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.onNodeWithTag("screen").performTouchInput {
            down(Offset(200f, 600f))
            repeat(5) { moveBy(Offset(0f, -30f)) }
            advanceEventTime(300)
            up()
        }
        composeRule.waitForIdle()
        val scrolled = rest - place(null)!!.y
        assertTrue("scrolled by $scrolled", scrolled > 50f)

        // Ten more than the list can take, at about 2000dp/s.
        composeRule.onNodeWithTag("screen").performTouchInput {
            down(Offset(200f, 300f))
            repeat(5) { moveBy(Offset(0f, (scrolled + viewConfiguration.touchSlop + 10f) / 5f)) }
            up()
        }
        composeRule.waitForIdle()
        assertTrue(open.value)
        assertEquals(rest, place(null)!!.y, 0.5f)
    }

    private fun onScreen(touch: TouchInjectionScope.() -> Unit) = composeRule.onNodeWithTag("screen").performTouchInput(touch)

    /** Moves what is under the finger by [by] and holds it there. */
    private fun TouchInjectionScope.drag(from: Float, by: Float) {
        down(Offset(200f, from))
        val slop = if (by < 0f) -viewConfiguration.touchSlop else viewConfiguration.touchSlop
        repeat(10) { moveBy(Offset(0f, (by + slop) / 10f)) }
        advanceEventTime(300)
    }

    private fun titleTop() = composeRule.onNodeWithText("Sheet").getUnclippedBoundsInRoot().top.value

    @Test
    fun aDragTheListScrolledFirstLeavesTheSheetAlone() {
        sheetWithTwoViews(root = 3_000.dp)
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        val title = titleTop()
        onScreen {
            drag(from = 600f, by = -100f)
            up()
        }
        composeRule.waitForIdle()
        assertEquals("scrolled", rest - 100f, place(null)!!.y, 1f)

        onScreen { drag(from = 300f, by = 250f) }
        composeRule.waitForIdle()
        assertEquals("the sheet under the finger", title, titleTop(), 0.5f)
        assertEquals("the list is at its top", rest, place(null)!!.y, 0.5f)
        onScreen { up() }
        composeRule.waitForIdle()
        assertTrue(open.value)
        assertEquals(title, titleTop(), 0.5f)

        onScreen {
            drag(from = 300f, by = 250f)
            up()
        }
        composeRule.waitForIdle()
        assertFalse("the next drag starts at the top", open.value)
    }

    @Test
    fun aMouseWheelPastTheTopLeavesTheSheetAlone() {
        sheetWithTwoViews(root = 3_000.dp)
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.onNodeWithTag("screen").performMouseInput {
            moveTo(Offset(200f, 400f))
            scroll(1f)
        }
        composeRule.waitForIdle()
        assertTrue("scrolled, was ${place(null)}, rest $rest", place(null)!!.y < rest - 20f)
        composeRule.onNodeWithTag("screen").performMouseInput { scroll(-5f) }
        composeRule.waitForIdle()
        assertEquals(rest, place(null)!!.y, 0.5f)
    }

    @Test
    fun aScreenReaderScrollAfterATapLeavesTheSheetAlone() {
        sheetWithTwoViews(root = 3_000.dp)
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        onScreen { click(Offset(200f, 400f)) }
        composeRule.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, -200f) }
        composeRule.waitForIdle()
        assertEquals(1, taps)
        assertEquals(rest, place(null)!!.y, 0.5f)
    }

    @Test
    fun aPageThatChangesUnderAPullLeavesTheSheetAtRest() {
        sheetWithTwoViews()
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        onScreen { drag(from = rest + 50f, by = 40f) }
        composeRule.waitForIdle()
        assertEquals(rest + 40f, place(null)!!.y, 1f)

        path.value = listOf("model")
        composeRule.waitForIdle()
        onScreen {
            moveBy(Offset(0f, 20f))
            up()
        }
        composeRule.waitForIdle()
        assertTrue(open.value)
        // The page is 100dp lower, so it starts 100dp further down.
        assertEquals(rest + 100f, place("model")!!.y, 1f)
    }

    @Test
    fun aSheetCaughtOnItsWayOutByItsBodyStaysUnderTheFinger() {
        sheetWithTwoViews()
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.mainClock.autoAdvance = false
        pullByTheTitle {
            advanceEventTime(300)
            up()
        }
        frames(3)
        val leaving = place(null)!!.y
        assertTrue("on its way out, was $leaving, rest $rest", leaving > rest + 100f && leaving < 750f)

        onScreen { drag(from = leaving + 40f, by = -40f) }
        frames(2)
        val held = place(null)!!.y
        assertTrue("part way, was $held, rest $rest", held > rest + 20f && held < 800f)
        frames(20)
        assertEquals(held, place(null)!!.y, 0f)

        onScreen {
            repeat(10) { moveBy(Offset(0f, (rest - held) / 10f)) }
            advanceEventTime(300)
            up()
        }
        frames(60)
        assertEquals(rest, place(null)!!.y, 0.5f)
        assertTrue("its owner still shows it", open.value)
    }

    @Test
    fun aSheetCaughtOnItsWayBackByItsBodyStaysUnderTheFinger() {
        sheetWithTwoViews()
        composeRule.waitForIdle()
        val rest = place(null)!!.y
        composeRule.mainClock.autoAdvance = false
        pullByTheTitle(by = 40f) {
            advanceEventTime(300)
            up()
        }
        frames(2)
        assertTrue("on its way back, was ${place(null)}, rest $rest", place(null)!!.y > rest + 5f)

        onScreen { drag(from = rest + 100f, by = 30f) }
        frames(2)
        val held = place(null)!!.y
        assertTrue("pulled down again, was $held, rest $rest", held > rest + 25f)
        frames(20)
        assertEquals(held, place(null)!!.y, 0f)

        onScreen { up() }
        frames(60)
        assertEquals(rest, place(null)!!.y, 0.5f)
        assertTrue(open.value)
    }

    @Test
    fun aSheetOpenedFromACardHasItsOwnEdges() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                RaisedCard(padding = RaisedCardPadding) {
                    Box(Modifier.fillMaxSize().testTag("screen")) {
                        TroupeMobileSheet(
                            visible = true,
                            onDismissRequest = {},
                            title = "Sheet",
                            bodyPadding = PaddingValues(0.dp),
                            footer = { ButtonRow { Box(Modifier.size(44.dp).testTag("button")) } },
                        ) { SheetRow("Model", end = { Box(Modifier.size(20.dp).testTag("end")) }) }
                    }
                }
            }
        }
        val screen = composeRule.onNodeWithTag("screen").getUnclippedBoundsInRoot()
        val end = composeRule.onNodeWithTag("end", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val button = composeRule.onNodeWithTag("button").getUnclippedBoundsInRoot()
        assertEquals(20f, (screen.right - end.right).value, 0.5f)
        assertEquals(20f, (button.left - screen.left).value, 0.5f)
    }
}
