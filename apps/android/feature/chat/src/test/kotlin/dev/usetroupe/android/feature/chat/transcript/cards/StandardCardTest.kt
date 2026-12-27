package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a reader sees and what a press sends, for the standard list: the desktop's `standard_tests.rs`. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w360dp-h800dp-xhdpi")
class StandardCardTest {
    @get:Rule
    val rule = createComposeRule()

    private val stage by lazy { CardStage(rule) }

    private fun shows(program: String) {
        stage.show(program)
        assertFalse("part of the card is missing", stage.says("could not be drawn") || stage.says("cannot be drawn") || stage.says("NOT A CARD"))
    }

    private fun type(label: String, words: String) {
        rule.onNode(hasContentDescription(label) and hasSetTextAction()).performScrollTo().performTextReplacement(words)
        rule.waitForIdle()
    }

    @Test
    fun `a form sends every field once the required one is filled`() {
        shows(CardStage.sample("form"))
        assertTrue(stage.says("As on the ticket"))
        stage.press("Book")
        assertTrue(stage.sent.isEmpty() && stage.says("This field is required"))
        type("Your name", "Ana")
        for (pick in listOf("A week", "Parking", "Send me news", "Red", "Full", "Book")) stage.press(pick)
        assertEquals(listOf("Book\n- Your name: Ana\n- Party: 2\n- Stay: 7\n- Extras: food, car\n- news: mail\n- Colours: b, r\n- Plan: f"), stage.sent)
    }

    @Test
    fun `only a primary button waits for the form`() {
        shows(CardStage.sample("form"))
        stage.press("Skip")
        assertTrue("${stage.sent}", stage.sent.single().startsWith("Skip it\n- Party: 2"))
    }

    @Test
    fun `a bound field changes what the card shows`() {
        shows("root = Stack([SwitchGroup(\"s\", [SwitchItem(\"Details\", \"\", \"on\")], \"clear\", \$show), \$show.on ? TextContent(\"Shown now\") : null])\n\$show = {on: false}")
        assertFalse(stage.says("Shown now"))
        stage.press("Details")
        assertTrue(stage.says("Shown now"))
    }

    @Test
    fun `a dialog opens over the page and stays while a list in it closes`() {
        shows(
            "root = Stack([Button(\"Edit\", Action([@Set(\$open, true)])), Modal(\"Edit it\", \$open, [TextContent(\"Inside\"), " +
                "Select(\"room\", [SelectItem(\"a\", \"Attic\"), SelectItem(\"b\", \"Barn\")], \"Pick a room\"), Button(\"Done\", Action([@Set(\$open, false)]))])])\n\$open = false",
        )
        assertFalse(stage.says("Inside"))
        stage.press("Edit")
        assertTrue(stage.says("Edit it") && stage.says("Inside"))
        stage.node("Pick a room").performClick()
        stage.node("Barn").performClick()
        rule.waitForIdle()
        assertTrue("the pick is in the field", stage.says("Barn"))
        assertFalse("the list closed", stage.says("Attic"))
        assertTrue("the dialog did not", stage.says("Inside"))
        stage.node("Done").performClick()
        rule.waitForIdle()
        assertFalse(stage.says("Inside"))
    }

    @Test
    fun `sections open side by side and the first one starts open`() {
        shows("""root = SectionBlock([SectionItem("a", "First", [TextContent("In first")]), SectionItem("b", "Second", [TextContent("In second")])])""")
        assertTrue(stage.says("In first") && !stage.says("In second"))
        stage.press("Second")
        assertTrue(stage.says("In first") && stage.says("In second"))
        stage.press("First")
        assertTrue(!stage.says("In first") && stage.says("In second"))
    }

    @Test
    fun `a tab and a fold show what they hold`() {
        shows(CardStage.sample("standard"))
        assertTrue(stage.says("Land at noon") && !stage.says("Later") && !stage.says("A coat"))
        stage.press("Costs")
        assertTrue(stage.says("Later") && !stage.says("Land at noon"))
        stage.press("What to pack")
        assertTrue(stage.says("A coat"))
        stage.press("Visas")
        assertTrue("one fold is open at the most", stage.says("None") && !stage.says("A coat"))
    }

    @Test
    fun `a press sends the follow-up the line or the card it was on`() {
        shows(
            """root = Stack([FollowUpBlock([FollowUpItem("Tell me more")]), ListBlock([ListItem("Plain"), ListItem("Paris", "France", null, "Go", Action([@ToAssistant("Plan a trip")]))]), tiles])
tiles = SnippetCardBlock([SnippetCardItem("x", IconText(Icon("sun"), "info", "m", "Sunny"), Text("number", "31")), SnippetCardItem("y", IconText(Icon("cloud"), "info", "m", "Cloudy"))], "grid", true, Action([@ToAssistant("Weather")]))""",
        )
        stage.press("Tell me more")
        stage.node("Plain").performScrollTo().performTouchInput { click() }
        stage.node("Paris").performScrollTo().performTouchInput { click() }
        stage.node("Sunny").performScrollTo().performTouchInput { click() }
        rule.waitForIdle()
        val card = """{"itemIndex":0,"itemId":"x","itemTitle":"Sunny","itemValue":"31"}"""
        assertEquals(listOf("Tell me more", "Plan a trip", "Weather\n\nSelected item: $card"), stage.sent)
    }

    @Test
    fun `a table draws the buttons in its cells`() {
        shows("""root = Table([Col("Task", ["Write", "Test"]), Col("Do", @Each(["Write", "Test"], "t", Button("Open " + t, Action([@ToAssistant("Open " + t)]))), "action")])""")
        assertTrue(stage.says("Task") && stage.says("Write"))
        stage.press("Open Test")
        assertEquals(listOf("Open Test"), stage.sent)
    }

    @Test
    fun `an edited table sends only what changed`() {
        shows("""root = EditableTable("stock", [{type: "text", key: "name", header: "Name"}, {type: "number", key: "left", header: "Left"}], [{id: "r1", values: ["Nails", 5]}])""")
        assertFalse(stage.says("Save changes"))
        type("Left", "50")
        assertTrue(stage.says("1 cell changed"))
        stage.press("Save changes")
        assertEquals(listOf("Save changes to stock\n- r1, Left: 50 (was 5)"), stage.sent)
        assertFalse("what was sent is the new start", stage.says("Save changes"))
        type("Left", "7")
        stage.press("Reset")
        assertFalse(stage.says("1 cell changed"))
        assertTrue(rule.onNode(hasContentDescription("Left") and hasSetTextAction()).fetchSemanticsNode().config[SemanticsProperties.EditableText].text == "50")
    }

    @Test
    fun `a card's sources are listed and cited`() {
        shows("""root = Card([TextContent("Water boils at 100 C [1].")], [{title: "Boiling", sourceName: "Physics", url: "https://physics.test/b"}])""")
        assertTrue(stage.says("Sources"))
        stage.node("Boiling (Physics)").performScrollTo().performTouchInput { click() }
        assertEquals(listOf("https://physics.test/b"), stage.links)
    }

    @Test
    fun `a notice appears with its flag`() {
        shows("root = Stack([Button(\"Save\", Action([@Set(\$saved, true)])), Callout(\"success\", \"Saved\", \"All **done**.\", \$saved)])\n\$saved = false")
        assertFalse(stage.says("Saved"))
        stage.press("Save")
        assertTrue(stage.says("Saved"))
    }

    @Test
    fun `while the reply arrives nothing is sent`() {
        stage.show("""root = Stack([FollowUpBlock([FollowUpItem("Tell me more")]), TextContent("Here")])""", streaming = true)
        stage.node("Tell me more").performTouchInput { click() }
        assertTrue(stage.sent.isEmpty())
    }

    private fun value(part: String) = SemanticsMatcher("says $part") { node ->
        node.config.getOrElseNullable(SemanticsProperties.ContentDescription) { null }.orEmpty().any { part in it }
    }

    @Test
    fun `every chart draws on a phone and says its values`() {
        val two = """["Mon", "Tue", "Wed"], [Series("Up", [3, 5, 2]), Series("Down", [1, 2, 4])]"""
        val whole = """["Tea", "Coffee"], [30, 70]"""
        val charts = listOf(
            "AreaChart($two, \"natural\")" to "Tue: Up 5, Down 2",
            "LineChart($two, \"step\")" to "Wed: Up 2, Down 4",
            "BarChart($two, \"stacked\")" to "Mon: Up 3, Down 1",
            "RadarChart($two)" to "Tue: Up 5, Down 2",
            "PieChart($whole, \"donut\", \"semiCircular\")" to "Coffee",
            "RadialChart($whole)" to "Tea",
            "SingleStackedBarChart($whole)" to "Coffee",
            "PieChart([Slice(\"Tea\", 1), Slice(\"Milk\", 2)], [])" to "Milk",
            "ScatterChart([ScatterSeries(\"Cars\", [Point(1, 2, 3), Point(4, 5, 9)])], \"Weight\", \"Speed\")" to "Cars",
            "BarChart([\"day\", \"views\"], [[\"Mon\", 100], [\"Tue\", 200]])" to "Tue: views 200",
        )
        shows("root = Stack([${charts.joinToString { "Card([${it.first}])" }}])")
        for ((chart, words) in charts) {
            assertTrue("$chart says $words", rule.onAllNodes(value(words), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() || stage.says(words))
        }
    }

    @Test
    fun `a tap on a chart shows the value and a second one hides it`() {
        shows("""root = LineChart(["Mon", "Tue", "Wed"], [Series("Up", [3, 5, 2]), Series("Down", [1, 2, 4])])""")
        val chart = rule.onNode(value("Tue: Up 5, Down 2"))
        fun said() = chart.fetchSemanticsNode().config.getOrElseNullable(SemanticsProperties.StateDescription) { null }
        chart.performTouchInput { click(Offset(width * 0.95f, height * 0.4f)) }
        rule.waitForIdle()
        assertEquals("Wed: Up 2, Down 4", said())
        chart.performTouchInput { click(Offset(width * 0.95f, height * 0.4f)) }
        rule.waitForIdle()
        assertEquals(null, said())
    }

    @Test
    fun `a long chart is stepped through with a screen reader`() {
        val days = (1..14).joinToString { "\"Day $it\"" }
        shows("root = LineChart([$days], [Series(\"Up\", [${(1..14).joinToString()}])])")
        val chart = rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.SetProgress))
        chart.performSemanticsAction(SemanticsActions.SetProgress) { it(3f) }
        rule.waitForIdle()
        assertEquals("Day 4: Up 4", chart.fetchSemanticsNode().config[SemanticsProperties.StateDescription])
    }

    @Test
    fun `every other component draws`() {
        val shown = listOf(
            """InlineHeader("Head", "Under")""" to "Under",
            """TextCallout("danger", "Careful", "It is **hot**")""" to "Careful",
            """ImageBlock("https://a.test/x.png", "A cat")""" to "A cat",
            """ImageGallery([{src: "https://a.test/x.png", alt: "Cat", details: "Asleep"}])""" to "Asleep",
            """Carousel([[TextContent("One")], [TextContent("Two")]], "sunk")""" to "Two",
            """EntityList([{left: "Total", right: "42"}], "default", {left: "Name", right: "Value"})""" to "Value",
            """Label("Named")""" to "Named",
            """DatePicker("when", "range")""" to "From",
            """OverviewCardBlock([OverviewCardItem("a", Text("text", "Sales"), MetricIndicatorInline("${'$'}9k", "this week", {direction: "up", value: 12})), OverviewCardItem("b", Text("text", "Costs"))])""" to "+12%",
            """ContextCardBlock([ContextCardItem("a", "Tip", "Drink water", "gray"), ContextCardItem("b", Tag("New"), "Rest")], "carousel")""" to "New",
            """VisualCardBlock([VisualCardItem(BoldText("text", "Bali"), "a", "https://a.test/b.png", Tag("Beach")), VisualCardItem(BoldText("text", "Oslo"))])""" to "Beach",
            """SnippetCardBlock([SnippetCardItem("a", ImageText("https://a.test/x.png", "", "Bus"), BoldText("number", "7", "-2%", "metric")), SnippetCardItem("b", IconText(Icon("nope", "travel"), "soft", "l", "Trip", "Soon", true, "vertical"))])""" to "-2%",
        )
        shows("root = Stack([${shown.joinToString { it.first }}])")
        for ((part, words) in shown) assertTrue(part, stage.says(words))
    }
}
