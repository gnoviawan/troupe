package dev.usetroupe.android.core.design

import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertHeightIsEqualTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.assertTopPositionInRootIsEqualTo
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import dev.usetroupe.android.core.design.sheet.ConfirmSheet
import dev.usetroupe.android.core.design.sheet.SheetHost
import dev.usetroupe.android.core.design.sheet.SheetLayer
import dev.usetroupe.android.core.design.sheet.TroupeMobileSheet
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

private const val FRAME_MS = 16

/** Sheets that a page's body opens under its header. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w400dp-h800dp-mdpi")
class SheetLayerTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val sheet = mutableStateOf<String?>(null)
    private val confirm = mutableStateOf(false)
    private var headerTaps = 0
    private lateinit var back: () -> Unit
    private var body: LayoutCoordinates? = null

    /** A 100dp header over [content], as a chat has it. */
    @Composable
    private fun Page(content: @Composable () -> Unit = { Sheet() }) = Column(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxWidth().height(100.dp).testTag("header").clickable { headerTaps++ }) { Text("Menu") }
        Box(Modifier.weight(1f).fillMaxWidth()) { content() }
    }

    @Composable
    private fun Sheet() {
        SheetHost(sheet.value) { title ->
            TroupeMobileSheet(visible = true, onDismissRequest = { sheet.value = null }, title = title) {
                Box(Modifier.fillMaxWidth().height(300.dp).onGloballyPositioned { body = it }) { Text("Body") }
                ConfirmSheet(
                    visible = confirm.value,
                    onDismissRequest = { confirm.value = false },
                    question = "Stop agent?",
                    confirmLabel = "Stop",
                    onConfirm = {},
                )
            }
        }
    }

    private fun show(reduced: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            val dispatcher = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            back = { composeRule.runOnUiThread { dispatcher.onBackPressed() } }
            TroupeTheme(dark = true, reducedMotion = reduced, content = content)
        }
        composeRule.waitForIdle()
    }

    private fun frames(count: Int) {
        repeat(count) {
            composeRule.runOnUiThread { Snapshot.sendApplyNotifications() }
            composeRule.waitForIdle()
            composeRule.mainClock.advanceTimeByFrame()
        }
        composeRule.waitForIdle()
    }

    private fun pane(title: String) = SemanticsMatcher.expectValue(SemanticsProperties.PaneTitle, title)

    private fun bodyTop() = composeRule.runOnUiThread { body!!.positionInRoot().y }

    @Test
    fun aTapOnTheHeaderUnderASheetClosesTheSheet() {
        show { SheetLayer { Page() } }
        composeRule.onNodeWithTag("header").performClick()
        assertEquals("without a sheet", 1, headerTaps)

        sheet.value = "Model"
        composeRule.waitForIdle()
        composeRule.onNode(pane("Model")).assertTopPositionInRootIsEqualTo(0.dp).assertHeightIsEqualTo(800.dp)
        composeRule.onNodeWithTag("header").performTouchInput { click() }
        composeRule.waitForIdle()
        assertEquals(1, headerTaps)
        assertEquals(null, sheet.value)
        composeRule.onNodeWithText("Body").assertDoesNotExist()

        composeRule.onNodeWithTag("header").performClick()
        assertEquals("the page takes touches again", 2, headerTaps)
    }

    @Test
    fun backClosesTheConfirmInASheetBeforeTheSheet() {
        sheet.value = "Work"
        show { SheetLayer { Page() } }
        confirm.value = true
        composeRule.waitForIdle()
        composeRule.onNode(pane("Stop agent?")).assertTopPositionInRootIsEqualTo(0.dp).assertHeightIsEqualTo(800.dp)

        back()
        composeRule.waitForIdle()
        assertFalse(confirm.value)
        assertEquals("Work", sheet.value)
        composeRule.onNodeWithText("Body").assertIsDisplayed()

        back()
        composeRule.waitForIdle()
        assertEquals(null, sheet.value)
    }

    @Test
    fun theOneOpenedLastIsOnTopAndHearsBackFirst() {
        val first = mutableStateOf(false)
        val second = mutableStateOf(true)
        show {
            SheetLayer {
                Page {
                    ConfirmSheet(visible = first.value, onDismissRequest = { first.value = false }, question = "Leave?", confirmLabel = "Leave", onConfirm = {})
                    TroupeMobileSheet(visible = second.value, onDismissRequest = { second.value = false }, title = "Queue") { Text("Body") }
                }
            }
        }
        first.value = true
        composeRule.waitForIdle()
        back()
        composeRule.waitForIdle()
        assertEquals("the sheet stays", listOf(false, true), listOf(first.value, second.value))
    }

    @Test
    fun aSheetGoesWithItsPage() {
        val pages = mutableStateListOf("chat")
        sheet.value = "Model"
        show { pages.forEach { SheetLayer { Page() } } }
        composeRule.onNodeWithText("Body").assertIsDisplayed()
        pages.clear()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Body").assertDoesNotExist()
    }

    @Test
    fun aSheetWhosePlaceLeavesThePagePlaysItsClose() {
        val there = mutableStateOf(true)
        sheet.value = "Model"
        show(reduced = false) { SheetLayer { Page { if (there.value) Sheet() } } }
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        there.value = false
        frames(5)
        assertTrue("on its way down from $open, was ${bodyTop()}", bodyTop() > open)
        frames(TroupeDurations.SHEET_CLOSE / FRAME_MS + 6)
        assertFalse(body!!.isAttached)

        composeRule.mainClock.autoAdvance = true
        composeRule.onNodeWithTag("header").performClick()
        assertEquals(1, headerTaps)
        there.value = true
        composeRule.waitForIdle()
        assertEquals(open, bodyTop(), 1f)
    }

    @Test
    fun aSheetAskedBackWhileItClosesStays() {
        sheet.value = "Model"
        show(reduced = false) { SheetLayer { Page() } }
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        sheet.value = null
        frames(5)
        sheet.value = "Model"
        frames(TroupeDurations.SHEET_OPEN / FRAME_MS + 30)
        assertEquals(open, bodyTop(), 1f)
        sheet.value = null
        frames(TroupeDurations.SHEET_CLOSE / FRAME_MS + 8)
        assertFalse(body!!.isAttached)
    }

    /** As when the page comes back from under another: what was typed in the sheet is there, and the sheet does not rise again. */
    @Test
    fun aSheetLeftOpenReturnsWithWhatWasTypedInIt() {
        val restoration = StateRestorationTester(composeRule)
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = false) {
                SheetLayer {
                    Page {
                        TroupeMobileSheet(visible = true, onDismissRequest = {}, title = "Rename") {
                            var text by rememberSaveable { mutableStateOf("") }
                            BasicTextField(text, { text = it }, Modifier.testTag("name").onGloballyPositioned { body = it })
                        }
                    }
                }
            }
        }
        composeRule.onNodeWithTag("name").performTextInput("Login")
        composeRule.waitForIdle()
        val open = bodyTop()
        composeRule.mainClock.autoAdvance = false
        restoration.emulateSavedInstanceStateRestore()
        frames(1)
        assertEquals(open, bodyTop(), 1f)
        composeRule.onNodeWithTag("name").assertTextEquals("Login")
    }

    @Test
    fun withoutALayerASheetIsDrawnWhereItIsCalled() {
        sheet.value = "Model"
        show { Page() }
        composeRule.onNodeWithText("Body").assertIsDisplayed()
        composeRule.onNode(pane("Model")).assertTopPositionInRootIsEqualTo(100.dp)
        composeRule.onNodeWithTag("header").performClick()
        assertEquals(1, headerTaps)
    }

    // Without native graphics a region is never made smaller, so nothing would count as covered.
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun aScreenReaderFindsTheSheetAndNotThePageUnderIt() {
        show { SheetLayer { Page() } }
        val header = composeRule.onNodeWithTag("header")
        assertTrue(header.isRead())
        sheet.value = "Model"
        composeRule.waitForIdle()
        assertTrue(composeRule.onNodeWithText("Body").isRead())
        assertFalse(header.isRead())
        sheet.value = null
        composeRule.waitForIdle()
        assertTrue(header.isRead())
    }

    /** Whether the accessibility tree, the one TalkBack walks, has this node. */
    private fun SemanticsNodeInteraction.isRead(): Boolean {
        val id = fetchSemanticsNode().id
        val view = (composeRule.onRoot().fetchSemanticsNode().root as ViewRootForTest).view
        // With accessibility off, as in a test, a node that is left out comes back empty and not as null.
        return composeRule.runOnIdle { view.accessibilityNodeProvider.createAccessibilityNodeInfo(id)?.className != null }
    }

    @Test
    fun aScrimTurnsTheIconsOfTheBarsItCoversLight() {
        val bars = DarkBars()
        show { CompositionLocalProvider(LocalDarkBars provides bars) { SheetLayer { Page() } } }
        assertEquals(listOf(false, false), listOf(bars.status, bars.navigation))
        sheet.value = "Work"
        composeRule.waitForIdle()
        assertEquals("the sheet itself is under the navigation bar", listOf(true, false), listOf(bars.status, bars.navigation))
        confirm.value = true
        composeRule.waitForIdle()
        assertEquals("a question over it is a sheet too", listOf(true, false), listOf(bars.status, bars.navigation))
        confirm.value = false
        sheet.value = null
        composeRule.waitForIdle()
        assertEquals(listOf(false, false), listOf(bars.status, bars.navigation))
    }
}
