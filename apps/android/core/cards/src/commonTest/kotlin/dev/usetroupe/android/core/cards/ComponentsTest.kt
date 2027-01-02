package dev.usetroupe.android.core.cards

import kotlin.test.Test
import kotlin.test.assertEquals

/** Programs that use the components of both lists as agents write them: every prop fits, and nothing is left out. */
class ComponentsTest {
    private fun assertWhole(program: String, vararg words: String) {
        val page = CardPage.open(program, "card")
        assertEquals(emptyList(), page.problems, program)
        val shown = page.shown()
        assertEquals(emptyList(), words.filter { it !in shown }, "$program shows $shown")
    }

    @Test
    fun charts() {
        val two = """["Mon", "Tue", "Wed"], [Series("Up", [3, 5, 2]), Series("Down", [1, 2, 4])]"""
        val whole = """["Tea", "Coffee"], [30, 70]"""
        for ((chart, words) in listOf(
            """AreaChart($two, "natural")""" to "Up",
            """LineChart($two, "step")""" to "Up",
            """BarChart($two, "stacked")""" to "Down",
            """HorizontalBarChart($two)""" to "Mon",
            """RadarChart($two)""" to "Tue",
            """PieChart($whole, "donut", "semiCircular")""" to "Coffee",
            """RadialChart($whole)""" to "Tea",
            """SingleStackedBarChart($whole)""" to "Coffee",
            """ScatterChart([ScatterSeries("Cars", [Point(1, 2, 3), Point(4, 5, 9)])], "Weight", "Speed")""" to "Weight",
        )) assertWhole("root = Card([$chart])", words)
    }

    @Test
    fun the_parts_of_a_report() {
        for ((part, words) in listOf(
            """InlineHeader("Head", "Under")""" to "Under",
            """TextCallout("danger", "Careful", "It is **hot**")""" to "Careful",
            """ImageBlock("https://a.test/x.png", "A cat")""" to "A cat",
            """ImageGallery([{src: "https://a.test/x.png", alt: "Cat", details: "Asleep"}])""" to "Asleep",
            """Carousel([[TextContent("One")], [TextContent("Two")]], "sunk")""" to "Two",
            """EntityList([{left: "Total", right: "42"}], "default", {left: "Name", right: "Value"})""" to "Value",
            """Label("Named")""" to "Named",
            """DatePicker("when", "range")""" to "when",
            """OverviewCardBlock([OverviewCardItem("a", Text("text", "Sales"), MetricIndicatorInline("$9k", "this week", {direction: "up", value: 12})), OverviewCardItem("b", Text("text", "Costs"))])""" to "Sales",
            """ContextCardBlock([ContextCardItem("a", "Tip", "Drink water", "gray"), ContextCardItem("b", Tag("New"), "Rest")], "carousel")""" to "New",
            """CompositeCardBlock([CompositeCardItem("a", ImageText("https://a.test/x.png", "Shoe", "Runner"), [TagBlock(["Red"])], {price: MetricIndicatorWithStrikethrough("$80", null, "$99"), button: Button("Buy")}), CompositeCardItem("b", null, [])])""" to "\$99",
            """VisualCardBlock([VisualCardItem(BoldText("text", "Bali"), "a", "https://a.test/b.png", Tag("Beach")), VisualCardItem(BoldText("text", "Oslo"))])""" to "Beach",
            """SnippetCardBlock([SnippetCardItem("a", ImageText("https://a.test/x.png", "", "Bus"), BoldText("number", "7", "-2%", "metric")), SnippetCardItem("b", IconText(Icon("nope", "travel"), "soft", "l", "Trip", "Soon", true, "vertical"))])""" to "-2%",
        )) assertWhole("root = Stack([$part])", words)
    }

    @Test
    fun the_parts_of_a_tool() {
        assertWhole(
            """
            root = Col([Box([Text("Boxed")], "row", 2, 3, "#0f766e", "lg", true), List(["First", ListItem("Second", "More on it", "9:00", [Badge("Tag", "purple", "clock")])], "number", true), Quote("Said so", "Someone"), Code("let a = 1", "rust"), Markdown("**Bold** words"), Label("A label"), Link("Docs", "https://example.com/docs"), Icon("map-pin", "lg", "info"), Image("https://example.com/a.png", "A hill"), Carousel([Card([Text("One")]), Card([Text("Two")])]), Celebration(true), Text("Done", null, null, null, true, true)])
            """.trimIndent(),
            "Boxed", "First", "Second", "More on it", "9:00", "Tag", "Said so", "Someone", "let a = 1", "A label", "Docs", "A hill", "One", "Two", "Done",
        )
    }
}
