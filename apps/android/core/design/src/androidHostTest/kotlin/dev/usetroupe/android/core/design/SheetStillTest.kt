package dev.usetroupe.android.core.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.SheetHeight
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import dev.usetroupe.android.core.design.sheet.sheetFrameHeight
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What stands still in a sheet while the rest of it scrolls, arrives or is searched. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w400dp-h800dp-mdpi")
class SheetStillTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val none = emptyList<String>()

    @Composable
    private fun Sheet(rows: Int, tall: Boolean, height: SheetHeight = SheetHeight.Frame(), onDismiss: () -> Unit = {}) = Box(Modifier.fillMaxSize().testTag("screen")) {
        TroupeMobileSheet(
            visible = true,
            onDismissRequest = onDismiss,
            title = "Show",
            bodyPadding = PaddingValues(0.dp),
            bodySpacing = 0.dp,
            tall = { tall },
            tallHeight = height,
            pinned = { Text("Studio") },
        ) {
            Box(Modifier.fillMaxWidth().height((rows * 50).dp).background(Color.White).testTag("rows"))
        }
    }

    @Test
    fun aListOfAnyLengthLeavesATallSheetWhereItIs() = assertEquals(none, composeRule.shiftsBetween(2, 40, except = { it == "rows" }, stays = "Close") { Sheet(it, tall = true) })

    @Test
    fun aSheetThatIsNotTallGrowsWithItsList() = assertEquals(
        listOf("Close: 200 up", "Show: 200 up", "Studio: 200 up"),
        composeRule.shiftsBetween(2, 6, except = { it == "rows" }) { Sheet(it, tall = false) },
    )

    @Test
    fun theListScrollsAndFadesUnderWhatStandsStill() {
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { Sheet(40, tall = true) } }
        val top = composeRule.onNodeWithTag("rows").getUnclippedBoundsInRoot().top.value.toInt()
        assertEquals("the first row is clear before", 1f, light(top + 3), 0.01f)

        val moved = composeRule.shiftsWhen {
            composeRule.onNode(hasScrollAction() and hasAnyDescendant(hasTestTag("rows"))).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 400f) }
        }

        assertEquals(listOf("rows: 400 up"), moved)
        composeRule.onNodeWithText("Studio").assertIsDisplayed()
        assertTrue("under it the list is ${light(top + 1)}", light(top + 1) < 0.3f)
        assertEquals("and clear further down", 1f, light(top + 60), 0.01f)
    }

    @Test
    fun aPullOnWhatStandsStillClosesTheSheet() {
        var closed = 0
        composeRule.setContent { TroupeTheme(reducedMotion = true) { Sheet(40, tall = true, onDismiss = { closed++ }) } }
        composeRule.onNodeWithText("Studio").performTouchInput { swipeDown(startY = centerY, endY = centerY + 300f) }
        composeRule.waitForIdle()
        assertEquals(1, closed)
    }

    /** Where the sheet starts, in dp from the top of the screen. */
    private fun top(height: SheetHeight, rows: Int = 40): Float {
        composeRule.setContent { TroupeTheme(reducedMotion = true) { Sheet(rows, tall = true, height = height) } }
        return composeRule.onNodeWithContentDescription("Close").getUnclippedBoundsInRoot().top.value
    }

    @Test
    fun aSheetThatKeepsItsHeightStartsInReachOfTheThumb() = assertEquals(224f, top(SheetHeight.Frame()), 1f)

    @Test
    @Config(sdk = [34], qualifiers = "w400dp-h1000dp-mdpi")
    fun onATallPhoneItIsNoTallerThan600() = assertEquals(400f, top(SheetHeight.Frame()), 1f)

    /** The handle 22, the title 46, what it needs 100 and the room under the last line 12. */
    @Test
    fun aSheetThatNeedsLessIsNoTallerThanThat() = assertEquals(620f, top(SheetHeight.Frame(needs = 100.dp)), 1f)

    @Test
    fun aPageToReadTakesNineTenthsOfTheScreen() = assertEquals(80f, top(SheetHeight.Page, rows = 1), 1f)

    @Test
    fun overTheKeyboardItTakesNoMoreThanNineTenthsOfWhatIsLeft() = assertEquals(450f, sheetFrameHeight(room = 500.dp, screen = 915.dp).value, 0.1f)

    @Test
    fun onAPhoneOnItsSideItTakesNineTenths() = assertEquals(370.8f, sheetFrameHeight(room = 412.dp, screen = 412.dp).value, 0.1f)

    /** 448 is the room over a keyboard on a phone of 800, and the 300 of [pinned] would leave the list about 20. */
    @Test
    fun whatStandsStillScrollsWithTheListWhereBothDoNotFitAndAFieldInItKeepsItsFocus() {
        var room by mutableStateOf(800.dp)
        composeRule.setContent {
            TroupeTheme(reducedMotion = true) {
                Box(Modifier.fillMaxWidth().height(room)) {
                    TroupeMobileSheet(
                        visible = true,
                        onDismissRequest = {},
                        title = "Switch branch",
                        tall = { true },
                        pinned = {
                            Box(Modifier.fillMaxWidth().height(250.dp).testTag("form"))
                            SheetSearchField("ma", {}, placeholder = "Find", label = "Find a branch")
                        },
                        footer = { Text("Switch") },
                    ) {
                        Box(Modifier.fillMaxWidth().height(400.dp))
                        Text("main")
                    }
                }
            }
        }
        composeRule.onNodeWithContentDescription("Find a branch").performClick()
        composeRule.onNodeWithText("main").performScrollTo()
        composeRule.onNodeWithTag("form").assertIsDisplayed()

        room = 448.dp
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Find a branch").assertIsFocused()
        composeRule.onNodeWithText("main").performScrollTo().assertIsDisplayed()
        composeRule.onNodeWithTag("form").assertIsNotDisplayed()
        composeRule.onNodeWithText("Switch").assertIsDisplayed()
    }

    @Test
    fun aSearchThatRunsIsSaidInThePlaceOfTheGlass() {
        assertEquals(none, composeRule.shiftsBetween(false, true, stays = "read") { SheetSearchField("read", {}, placeholder = "Search", label = "Search files", busy = it) })
        composeRule.onNodeWithContentDescription("Searching").assertIsDisplayed()
    }

    /** How light the sheet is [y] px from the top of the screen; its rows are white. */
    private fun light(y: Int): Float = composeRule.onNodeWithTag("screen").captureToImage().toPixelMap().let { it[it.width / 2, y].red }
}
