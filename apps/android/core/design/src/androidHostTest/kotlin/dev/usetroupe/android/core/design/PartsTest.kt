package dev.usetroupe.android.core.design

import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.SnapSpec
import androidx.compose.animation.core.SpringSpec
import androidx.compose.animation.core.TweenSpec
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.assertTouchHeightIsEqualTo
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import dev.usetroupe.android.core.design.sheet.SheetRow
import dev.usetroupe.android.core.design.sheet.SheetSearchField
import dev.usetroupe.android.core.design.sheet.SheetSwitchRow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w360dp-h800dp-mdpi")
class PartsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun show(fontScale: Float = 1f, dark: Boolean = true, content: @Composable () -> Unit) = composeRule.setContent {
        TroupeTheme(dark = dark, reducedMotion = false) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) { content() }
        }
    }

    @Test
    fun aRowOpensOnATapAndAsksForItsMenuOnAHold() {
        val seen = mutableListOf<String>()
        show { ListRow("Add dark mode", { seen += "open" }, Modifier.testTag("row"), quiet = "Done", onLongClick = { seen += "menu" }) }
        composeRule.onNodeWithTag("row").assertHeightIsAtLeast(58.dp).performClick()
        composeRule.onNodeWithTag("row").performTouchInput { longClick() }
        assertEquals(listOf("open", "menu"), seen)
    }

    @Test
    fun aRowSaysItsMarkInWords() {
        show { ListRow("Fix the login", {}, Modifier.testTag("row"), mark = RowMark.Spinner("Working"), meta = "2m") }
        composeRule.onNodeWithTag("row")
            .assert(SemanticsMatcher.expectValue(SemanticsProperties.ContentDescription, listOf("Working")))
            .assertHeightIsAtLeast(44.dp)
    }

    @Test
    fun aSheetRowThatIsOnSaysSoAlsoWhenThereIsNothingToTap() {
        show { SheetRow("main", Modifier.testTag("row"), subtitle = "1 ahead of origin", selected = true) }
        composeRule.onNodeWithText("main").assert(SemanticsMatcher.expectValue(SemanticsProperties.Selected, true))
    }

    /** Past the words, half way down. */
    private fun rowColour() = composeRule.onNodeWithTag("row").captureToImage().toPixelMap().let { it[350, it.height / 2] }

    @Test
    fun aPressedRowFillsAfterFiftyMillisecondsAndAScrollNeverLightsItUp() {
        show {
            Column(Modifier.background(TroupeTheme.colors.background).verticalScroll(rememberScrollState())) {
                ListRow("Add dark mode", {}, Modifier.testTag("row"), quiet = "Done")
                Box(Modifier.fillMaxWidth().height(2000.dp))
            }
        }
        val rest = rowColour()
        composeRule.mainClock.autoAdvance = false
        composeRule.onNodeWithTag("row").performTouchInput { down(center) }
        composeRule.mainClock.advanceTimeBy(32)
        assertEquals("nothing yet", rest, rowColour())
        composeRule.mainClock.advanceTimeBy(200)
        assertNotEquals("filled", rest, rowColour())
        composeRule.onNodeWithTag("row").performTouchInput { moveBy(Offset(0f, -40f)) }
        composeRule.mainClock.advanceTimeBy(300)
        composeRule.onNodeWithTag("row").performTouchInput { up() }
        composeRule.mainClock.advanceTimeBy(300)
        composeRule.onNodeWithTag("row").performTouchInput {
            down(center)
            moveBy(Offset(0f, 30f), delayMillis = 16)
        }
        composeRule.mainClock.advanceTimeBy(300)
        assertEquals("a scroll", rest, rowColour())
    }

    @Test
    fun aSwitchRowTurnsOverFromItsWordsAndSaysWhyItCannot() {
        var on by mutableStateOf(false)
        var allowed by mutableStateOf(true)
        show { SheetSwitchRow("Use in chats", on, { on = it }, Modifier.testTag("row"), subtitle = "From the next chat on", enabled = allowed, reason = "This phone can only watch") }
        composeRule.onNodeWithTag("row").assertIsOff()
        composeRule.onNodeWithText("Use in chats", useUnmergedTree = true).performClick()
        composeRule.onNodeWithTag("row").assertIsOn()
        composeRule.onNodeWithText("This phone can only watch").assertDoesNotExist()

        allowed = false
        composeRule.onNodeWithText("This phone can only watch").assertExists()
        composeRule.onNodeWithTag("row").assertIsNotEnabled().performClick()
        assertTrue(on)
    }

    @Test
    fun aSwitchInARowKeepsItsTapToItself() {
        val seen = mutableListOf<String>()
        show { SheetRow("Linear", end = { TroupeSwitch(false, { seen += "switch $it" }, "Use Linear in chats") }, onClick = { seen += "open" }) }
        composeRule.onNodeWithContentDescription("Use Linear in chats").assertTouchHeightIsEqualTo(48.dp).performClick()
        composeRule.onNodeWithText("Linear").performClick()
        assertEquals(listOf("switch true", "open"), seen)
    }

    @Test
    fun aSegmentPicksOneAndATickBoxPicksMany() {
        var view by mutableStateOf("Inbox")
        var ticked by mutableStateOf(false)
        show {
            Column {
                Segment(listOf("Inbox", "Focus").map { SegmentOption(it, it) }, view, { view = it }, "View")
                TickBox(ticked, { ticked = it }, "theme.css in the commit")
            }
        }
        composeRule.onNodeWithText("Focus").performClick()
        composeRule.onNodeWithText("Focus").assertIsSelected()
        composeRule.onNodeWithContentDescription("theme.css in the commit").assertHeightIsAtLeast(48.dp).performClick()
        composeRule.onNodeWithContentDescription("theme.css in the commit").assertIsOn()
    }

    @Test
    fun buttonsShareALineAndWrapWhenTheTextIsLarge() {
        var scale by mutableStateOf(1f)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(1f, scale)) {
                    ButtonRow(Modifier.width(320.dp)) {
                        listOf("Allow once", "Always", "Reject").forEach { TroupeButton(it, {}, Modifier.testTag(it), size = TroupeButtonSize.Phone) }
                    }
                }
            }
        }
        fun bounds(tag: String) = composeRule.onNodeWithTag(tag).getUnclippedBoundsInRoot()
        assertEquals(bounds("Allow once").top, bounds("Reject").top)
        assertEquals(320f, bounds("Reject").right.value, 2f)

        scale = 2f
        composeRule.waitForIdle()
        assertTrue(bounds("Reject").top >= bounds("Allow once").bottom)
        assertTrue(bounds("Reject").right <= 320.dp)
        composeRule.onNodeWithText("Allow once").assertExists()
    }

    @Test
    fun equalButtonsHaveOneWidthUnlessALabelNeedsMore() {
        var first by mutableStateOf("Allow once")
        show {
            ButtonRow(Modifier.width(320.dp), equal = true) {
                TroupeButton(first, {}, Modifier.testTag("first"), size = TroupeButtonSize.Phone)
                TroupeButton("Reject", {}, Modifier.testTag("second"), size = TroupeButtonSize.Phone)
            }
        }
        fun width(tag: String) = composeRule.onNodeWithTag(tag).getUnclippedBoundsInRoot().let { it.right - it.left }.value
        assertEquals(156f, width("first"), 0f)
        assertEquals(156f, width("second"), 0f)

        first = "Allow the whole session"
        composeRule.waitForIdle()
        assertTrue(width("first") > 156f)
        // Not hasVisualOverflow: it is also true for a line that is shorter than the room it has.
        val label = textOf(first)
        assertEquals(1, label.lineCount)
        assertFalse(label.isLineEllipsized(0))
        assertEquals(320f, width("first") + 8f + width("second"), 1f)
    }

    @Test
    fun theMainButtonIsTheWidestAsLongAsEveryLabelFits() {
        var labels by mutableStateOf(listOf("Add", "Cancel"))
        var scale by mutableStateOf(1f)
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(1f, scale)) {
                    ButtonRow(Modifier.width(320.dp)) {
                        labels.forEachIndexed { i, label ->
                            TroupeButton(label, {}, Modifier.testTag(label), variant = if (i == 0) TroupeButtonVariant.Primary else TroupeButtonVariant.Secondary, size = TroupeButtonSize.Phone)
                        }
                    }
                }
            }
        }
        fun bounds() = labels.map { composeRule.onNodeWithTag(it).getUnclippedBoundsInRoot() }
        fun widths() = bounds().map { (it.right - it.left).value }
        fun allOnOneLine() = labels.forEach { label ->
            assertEquals("$label at $scale", 1, textOf(label).lineCount)
            assertFalse("$label at $scale", textOf(label).isLineEllipsized(0))
        }

        assertEquals("1.3 parts of 312, and 1", listOf(176f, 135f), widths())
        labels = listOf("Start", "Ask first", "Not yet")
        composeRule.waitForIdle()
        assertEquals("1.3 parts of 304, and 1 twice", listOf(119f, 92f, 92f), widths())
        allOnOneLine()

        // No room for 1.3 parts: each is as wide as its label asks, on as many lines as before.
        scale = 1.5f
        composeRule.waitForIdle()
        assertTrue("${widths()}", widths()[0] < widths()[1])
        allOnOneLine()
        scale = 2f
        composeRule.waitForIdle()
        allOnOneLine()
        assertTrue(bounds().all { it.right <= 320.dp })
    }

    private fun textOf(words: String) = layoutOf(composeRule.onNodeWithText(words, useUnmergedTree = true))

    private fun layoutOf(text: SemanticsNodeInteraction): TextLayoutResult {
        val found = mutableListOf<TextLayoutResult>()
        val node = text.fetchSemanticsNode()
        composeRule.runOnIdle { node.config[SemanticsActions.GetTextLayoutResult].action!!(found) }
        return found.single()
    }

    @Test
    fun aLongOptionKeepsAllItsWordsAndOneWithoutEndShowsThatItIsCut() {
        val option = "Yes, and don't ask again for bun run test commands in this project"
        val endless = List(60) { "word$it" }.joinToString(" ")
        show(fontScale = 2f) {
            ButtonRow(Modifier.width(320.dp)) {
                listOf("Yes", option, endless).forEach { TroupeButton(it, {}, Modifier.testTag(it), size = TroupeButtonSize.Phone) }
            }
        }
        assertFalse(textOf(option).hasVisualOverflow)
        assertTrue(composeRule.onNodeWithTag(option).getUnclippedBoundsInRoot().right <= 320.dp)
        val cut = textOf(endless)
        assertTrue(cut.isLineEllipsized(cut.lineCount - 1))
    }

    @Test
    fun theButtonsAndRowsOfARaisedCardEndFourteenFromItsSides() {
        show {
            Column {
                RaisedCard(padding = RaisedCardPadding) {
                    CardTitle("Run this command?", Modifier.testTag("title"), mark = RowMark.Dot(Color.Yellow, "Needs you"))
                    ButtonRow { TroupeButton("Allow once", {}, Modifier.testTag("button"), size = TroupeButtonSize.Phone) }
                }
                RaisedCard { ListRow("Clean up", {}, meta = "now") }
            }
        }
        fun sides(node: SemanticsNodeInteraction) = node.getUnclippedBoundsInRoot().let { it.left.value to it.right.value }
        assertEquals(28f to 338f, sides(composeRule.onNodeWithTag("title")))
        assertEquals(22f to 338f, sides(composeRule.onNodeWithTag("button")))
        assertEquals(338f, sides(composeRule.onNodeWithText("now", useUnmergedTree = true)).second, 0f)
    }

    /** From above the card to below it, through its middle. */
    private fun edgeColours(tag: String) = composeRule.onNodeWithTag(tag).captureToImage().toPixelMap().let { map -> List(map.height) { map[180, it] } }

    /** A shadow is dithered, so a pixel may be one step off. */
    private fun assertSameEdge() = edgeColours("still").zip(edgeColours("moving")).forEachIndexed { y, (still, moving) ->
        assertEquals("line $y", still.red, moving.red, 2f / 255f)
    }

    @Test
    fun aCardThatFollowsItsContentKeepsItsShadowAndHairline() {
        var tall by mutableStateOf(false)
        show(dark = false) {
            Column {
                listOf("still" to false, "moving" to true).forEach { (tag, moves) ->
                    Box(Modifier.testTag(tag).background(TroupeTheme.colors.background).padding(vertical = 30.dp)) {
                        RaisedCard(animateHeight = moves) { Box(Modifier.height(if (tall) 160.dp else 60.dp)) }
                    }
                }
            }
        }
        val still = edgeColours("still")
        assertNotEquals("a shadow right under the card", still.first(), still[92])
        assertSameEdge()

        composeRule.mainClock.autoAdvance = false
        composeRule.runOnUiThread {
            tall = true
            Snapshot.sendApplyNotifications()
        }
        composeRule.mainClock.advanceTimeBy(80)
        val height = composeRule.onNodeWithTag("moving").getUnclippedBoundsInRoot().height
        assertTrue("$height", height > 121.dp && height < 219.dp)
        composeRule.mainClock.advanceTimeBy(400)
        assertSameEdge()
    }

    @Test
    fun aFileNameStaysWholeAtALargeTextSize() {
        show(fontScale = 2f) {
            ListRow(
                "settings.tsx",
                {},
                meta = "+86 −12",
                quiet = "src/pages",
                leading = { TickBox(true, {}, "settings.tsx in the commit") },
                trailing = { Box(Modifier.width(18.dp)) },
            )
        }
        assertEquals(1, textOf("settings.tsx").lineCount)
        assertFalse(textOf("+86 −12").hasVisualOverflow)
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-mdpi")
    fun onANarrowPhoneAValueGoesUnderATitleThatNeedsTheLine() {
        show {
            Column {
                SheetRow("Accounts and usage", icon = TroupeIcons.Plus, value = "71% used", chevron = true, onClick = {})
                SheetRow("Skills", icon = TroupeIcons.Plus, value = "18", chevron = true, onClick = {})
            }
        }
        assertFalse(textOf("Accounts and usage").hasVisualOverflow)
        assertTrue(place("71% used").top >= place("Accounts and usage").bottom)
        assertTrue("a short one stays beside its title", place("18").top < place("Skills").bottom)
    }

    @Test
    fun atALargeTextSizeWhatHappensInARowTakesTwoLines() {
        show(fontScale = 1.5f) { ListRow("Rename", {}, strong = "#12498", quiet = "Review asked, Draft, Checks failed", meta = "12 Dec") }
        val said = textOf("Review asked, Draft, Checks failed")
        assertEquals(2, said.lineCount)
        assertFalse(said.isLineEllipsized(1))
    }

    private fun place(text: String) = composeRule.onNodeWithText(text, useUnmergedTree = true).getUnclippedBoundsInRoot()

    /** Not hasVisualOverflow: it is also true for a line that is shorter than the room it has. */
    private fun assertWhole(words: String) = textOf(words).let { assertFalse(words, it.isLineEllipsized(it.lineCount - 1)) }

    @Composable
    private fun Renamed() = ListRow("primary-button.tsx", {}, strong = "old and new name go in together", quiet = "src/ui")

    @Test
    @Config(qualifiers = "w320dp-h640dp-mdpi")
    fun onANarrowPhoneTheNoteOfAFileIsReadWholeAndItsFolderStaysUnderIt() {
        show { Renamed() }
        assertWhole("old and new name go in together")
        assertTrue(place("src/ui").top >= place("old and new name go in together").bottom)
    }

    @Test
    fun atALargeTextSizeTheNoteOfAFileIsReadWholeAndItsFolderStaysUnderIt() {
        show(fontScale = 1.5f) { Renamed() }
        assertWhole("old and new name go in together")
        assertTrue(place("src/ui").top >= place("old and new name go in together").bottom)
    }

    @Test
    fun theNoteHasItsOwnLineFromTheSameTextSizeOnAsItsFolder() {
        show(fontScale = 1.4f) { Renamed() }
        assertWhole("old and new name go in together")
        assertTrue(place("src/ui").top >= place("old and new name go in together").bottom)
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-mdpi")
    fun onANarrowPhoneAShortWordStaysBesideANameOverHalfTheLine() {
        show { ListRow("migrate", {}, strong = "old and new name go in", quiet = "ui") }
        val name = textOf("old and new name go in")
        assertTrue("over the 45% of a normal phone, was ${name.getLineRight(0)}", name.getLineRight(0) > 0.45f * narrowLine)
        assertWhole("old and new name go in")
        assertEquals(1, name.lineCount)
        assertEquals(place("old and new name go in").top, place("ui").top)
    }

    /** The words of a row on a phone of 320dp. */
    private val narrowLine = 320 - 28 - 20

    @Test
    @Config(qualifiers = "w320dp-h640dp-mdpi")
    fun onANarrowPhoneNothingThatHasRoomOnALineOfItsOwnFades() {
        val counts = 2..24
        fun strong(n: Int) = "$n old and new name go in"
        fun quiet(n: Int) = "$n" + "i".repeat(2 * n)
        fun title(n: Int) = "$n" + "n".repeat(n)
        show { Column { counts.forEach { ListRow(title(it), {}, meta = "at $it", strong = strong(it), quiet = quiet(it)) } } }
        val folders = counts.groupBy { place(quiet(it)).top == place(strong(it)).top }
        assertEquals("some beside, some under", setOf(true, false), folders.keys)
        folders.getValue(true).forEach { n -> textOf(quiet(n)).let { assertTrue(quiet(n), it.getLineRight(0) + 20 <= it.size.width) } }
        val times = counts.filter { textOf(title(it)).getLineRight(0) + 24 <= narrowLine }.groupBy { place("at $it").top < place(title(it)).bottom }
        assertEquals("some beside, some under", setOf(true, false), times.keys)
        times.getValue(true).forEach { n -> textOf(title(n)).let { assertTrue(title(n), it.getLineRight(0) + 24 <= it.size.width) } }
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-mdpi")
    fun theMarkOfAnAgentStaysBesideTheFirstOfTwoLines() {
        val name = "old and new name go in together"
        show { ListRow("Fix the login", {}, strong = name, quiet = "Needs you", glyph = { Box(Modifier.size(13.dp).testTag("mark")) }) }
        assertTrue(place("Needs you").top >= place(name).bottom)
        val mark = composeRule.onNodeWithTag("mark", useUnmergedTree = true).getUnclippedBoundsInRoot()
        val line = place(name).top.value + textOf(name).getLineBottom(0) / 2
        assertEquals(line, (mark.top.value + mark.bottom.value) / 2, 1f)
    }

    @Test
    fun onANormalPhoneTheSecondLineStaysOneLine() {
        show { Renamed() }
        assertTrue(textOf("old and new name go in together").isLineEllipsized(0))
        assertEquals(place("old and new name go in together").top, place("src/ui").top)
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-mdpi")
    fun onANarrowPhoneTheTimeMakesRoomForATitleThatIsWholeWithoutIt() {
        val endless = List(20) { "word" }.joinToString(" ")
        show {
            Column {
                ListRow("Release smoke tests, again", {}, meta = "Yesterday 18:40", quiet = "2 terminals")
                ListRow("Clean dev setup", {}, meta = "12 Dec")
                ListRow(endless, {}, meta = "9:38 AM")
            }
        }
        assertFalse(textOf("Release smoke tests, again").hasVisualOverflow)
        assertTrue(place("Yesterday 18:40").top >= place("Release smoke tests, again").bottom)
        assertTrue("a short one keeps its time beside it", place("12 Dec").top < place("Clean dev setup").bottom)
        assertTrue("one that is cut either way does too", place("9:38 AM").top < place(endless).bottom)
    }

    @Test
    fun atALargeTextSizeTheTimeMakesRoomForATitleThatIsWholeWithoutIt() {
        show(fontScale = 1.5f) { ListRow("Release smoke tests of the web", {}, meta = "Yesterday 18:40", quiet = "2 terminals") }
        assertFalse(textOf("Release smoke tests of the web").hasVisualOverflow)
        assertTrue(place("Yesterday 18:40").top >= place("Release smoke tests of the web").bottom)
    }

    @Test
    fun theWordsOfASegmentHaveOneSize() {
        val words = listOf("Pull requests", "Issues", "Checks")
        show(fontScale = 1.5f) {
            Column {
                Segment(words.map { SegmentOption(it, it) }, "Issues", {}, "List", Modifier.width(320.dp))
                words.forEach { Text(it, style = TroupeTheme.typography.control) }
            }
        }
        // A text that shrinks by itself still names the size it was given, so this looks at the drawn width.
        val shares = words.map { word ->
            val (drawn, full) = List(2) { layoutOf(composeRule.onAllNodesWithText(word, useUnmergedTree = true)[it]) }
            assertFalse(word, drawn.hasVisualOverflow)
            drawn.getLineRight(0).minus(drawn.getLineLeft(0)) / full.getLineRight(0)
        }
        assertTrue("smaller than asked for: $shares", shares.max() < 0.95f)
        assertTrue("all by the same: $shares", shares.max() - shares.min() < 0.03f)
    }

    @Test
    fun theLineUnderATitleTakesTwoLinesAtALargeTextSize() {
        val line = "Live · bun run dev · troupe-web"
        show(fontScale = 1.5f) { PageHeader("dev server", onBack = {}, line = line, lineDot = Color.Green) { HeaderAction(TroupeIcons.MoreHorizontal, "Actions", {}) } }
        assertEquals(2, textOf(line).lineCount)
        assertFalse(textOf(line).hasVisualOverflow)
    }

    @Test
    fun aFieldThatOpensWithWordsGoesOnBehindThem() {
        val typed = mutableListOf<String>()
        show {
            Column {
                SearchField("upload", { typed += it }, "Search", "Page")
                SheetSearchField("main", { typed += it }, "Search", "Sheet")
            }
        }
        composeRule.onNodeWithContentDescription("Page").performTextInput("s")
        composeRule.onNodeWithContentDescription("Sheet").performTextInput("2")
        assertEquals(listOf("uploads", "main2"), typed)
    }

    @Test
    fun aLetterThatComesWithTheFocusGoesBehindTheWords() {
        val typed = mutableListOf<String>()
        show { SearchField("upload", { typed += it }, "Search", "Page") }
        val field = composeRule.onNodeWithContentDescription("Page").fetchSemanticsNode().config
        // Nothing is drawn between the two, as with a keyboard that is open already.
        composeRule.runOnIdle {
            field[SemanticsActions.RequestFocus].action!!()
            field[SemanticsActions.InsertTextAtCursor].action!!(AnnotatedString("s"))
        }
        assertEquals(listOf("uploads"), typed)
    }

    @Test
    fun aLongLineShowsItsStartUntilItGetsTheFocus() {
        show { SearchField("HHHH" + " ".repeat(300) + ".", {}, "Search", "Page") }
        val field = composeRule.onNodeWithContentDescription("Page")
        // The first letters, behind the icon.
        fun letters(): Boolean {
            val drawn = field.captureToImage().toPixelMap()
            return (46..70).map { drawn[it, drawn.height / 2].red }.let { it.max() - it.min() > 0.3f }
        }
        assertTrue("its start", letters())
        field.performSemanticsAction(SemanticsActions.RequestFocus)
        composeRule.waitForIdle()
        assertFalse("its end, where the cursor is", letters())
    }

    @Test
    fun aTapPutsTheCursorWhereTheFingerIs() {
        val typed = mutableListOf<String>()
        show { SearchField("upload", { typed += it }, "Search", "Page") }
        val field = composeRule.onNodeWithContentDescription("Page")
        field.performTouchInput { click(Offset(2f, centerY)) }
        field.performTextInput("re")
        assertEquals(listOf("reupload"), typed)
    }

    @Test
    fun aPageThatAnswersAFrameLateDoesNotMoveTheCursor() {
        var words by mutableStateOf("ac")
        val told = mutableListOf<String>()
        show { SearchField(words, { told += it }, "Search", "Page") }
        val field = composeRule.onNodeWithContentDescription("Page")
        field.performClick()
        field.performSemanticsAction(SemanticsActions.SetSelection) { it(1, 1, true) }
        fun type(letter: String) {
            field.performTextInput(letter)
            composeRule.mainClock.advanceTimeByFrame()
            composeRule.runOnIdle { words = told.last() }
        }
        type("b")
        type("d")
        assertEquals(listOf("abc", "abdc"), told)
    }

    @Test
    fun aTapCountsAlsoWhereTheCursorStoodBeforeTheWordsChanged() {
        var words by mutableStateOf("up")
        show { SearchField(words, { words = it }, "Search", "Page") }
        val field = composeRule.onNodeWithContentDescription("Page")
        field.performClick().performImeAction()
        composeRule.runOnIdle { words = "upload" }
        // The words start behind the icon: 14 + 19 + 10.
        val behindUp = 43f + textOf("upload").getHorizontalPosition(2, usePrimaryDirection = true)
        field.performTouchInput { click(Offset(behindUp, centerY)) }
        field.performTextInput("-")
        composeRule.runOnIdle { assertEquals("up-load", words) }
    }

    @Test
    fun aSuggestionLeavesTheCursorBehindIt() {
        var words by mutableStateOf("")
        show { SearchField(words, { words = it }, "Search", "Page") }
        val field = composeRule.onNodeWithContentDescription("Page")
        field.performClick()
        composeRule.runOnIdle { words = "Work" }
        field.performTextInput(" 2")
        composeRule.runOnIdle { assertEquals("Work 2", words) }
    }

    @Test
    fun onlyARowOfAPickOneListSaysThatItIsNotSelected() {
        show {
            Column {
                SheetRow("Notifications", Modifier.testTag("plain"), onClick = {})
                SheetRow("Haiku", Modifier.testTag("pick"), selected = false, onClick = {})
            }
        }
        composeRule.onNodeWithTag("plain").assert(SemanticsMatcher.keyNotDefined(SemanticsProperties.Selected))
        composeRule.onNodeWithTag("pick").assertIsNotSelected()
    }

    @Test
    fun aLongCommandScrollsAndTheButtonUnderItStays() {
        show(fontScale = 2f) {
            Column(Modifier.height(300.dp)) {
                CommandBox(List(37) { "echo line $it" }.joinToString("\n"), Modifier.weight(1f, fill = false).testTag("command"))
                TroupeButton("Allow once", {}, size = TroupeButtonSize.Phone)
            }
        }
        assertTrue(composeRule.onNodeWithText("Allow once").getUnclippedBoundsInRoot().bottom <= 300.dp)
        composeRule.onNodeWithTag("command").assert(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange))
    }

    @Test
    fun theEdgeOfAScrollBoxIsSoftOnlyWhileThereIsMore() {
        lateinit var state: androidx.compose.foundation.ScrollState
        show {
            state = rememberScrollState()
            Box(Modifier.background(Color.Black)) {
                ScrollBox(Modifier.testTag("box").width(100.dp), maxHeight = 100.dp, state = state) {
                    Box(Modifier.fillMaxWidth().height(300.dp).background(Color.White))
                }
            }
        }
        fun lastLine() = composeRule.onNodeWithTag("box").captureToImage().toPixelMap()[50, 98].red
        assertTrue("soft, was ${lastLine()}", lastLine() < 0.2f)
        composeRule.runOnIdle { state.dispatchRawDelta(200f) }
        composeRule.waitForIdle()
        assertEquals(1f, lastLine(), 0f)
    }

    @Test
    fun theMovesHaveTheirValuesAndAreInstantWithoutAnimations() {
        val full = TroupeMotion.of(reduced = false)
        val letGo = full.letGo<Float>() as SpringSpec<Float>
        assertEquals(1f to 600f, letGo.dampingRatio to letGo.stiffness)
        val travel = full.travel<Float>() as SpringSpec<Float>
        assertEquals(1f to 320f, travel.dampingRatio to travel.stiffness)
        assertEquals(listOf(250, 200, 300, 200, 250, 200, 150, 90), full.tweens())

        val none = TroupeMotion.of(reduced = true)
        listOf<FiniteAnimationSpec<Float>>(none.letGo(), none.travel(), none.page(true), none.sheet(false), none.card(true), none.part(false)).forEach {
            assertTrue("$it", it is SnapSpec<Float>)
        }
        assertEquals(EnterTransition.None to ExitTransition.None, none.partIn to none.partOut)
    }

    private fun TroupeMotion.tweens() = listOf<FiniteAnimationSpec<Float>>(page(true), page(false), sheet(true), sheet(false), card(true), card(false), part(true), part(false))
        .map { (it as TweenSpec<Float>).durationMillis }

    private fun path(from: Float, to: Float, velocity: Float, past: Float = 0f, reduced: Boolean = false): List<Float> {
        val seen = mutableListOf<Float>()
        composeRule.setContent {
            LaunchedEffect(Unit) { letGo(from, to, velocity, TroupeMotion.of(reduced), past) { seen += it } }
        }
        composeRule.waitForIdle()
        return seen
    }

    @Test
    fun whatTheFingerLetsGoOfLandsAndNeverGoesPast() {
        val path = path(from = -40f, to = 0f, velocity = 9000f)
        assertEquals(0f, path.last(), 0f)
        assertTrue("$path", path.none { it > 0f })
    }

    @Test
    fun aThingThrownAwayFromItsPlaceFliesOnBeforeItTurnsRound() {
        val path = path(from = -40f, to = 0f, velocity = -2000f)
        assertTrue("$path", path.min() < -55f)
        assertEquals(0f, path.last(), 0f)
    }

    @Test
    fun whatLeavesIsOutQuicklyAndStopsThere() {
        val path = path(from = -100f, to = -400f, velocity = -1500f, past = 120f)
        assertEquals(-400f, path.last(), 0f)
        assertTrue("${path.size} frames", path.size * 16 < 200)
    }

    @Test
    fun withoutAnimationsItIsThereAtOnce() = assertEquals(listOf(0f), path(from = -40f, to = 0f, velocity = 900f, reduced = true))
}
